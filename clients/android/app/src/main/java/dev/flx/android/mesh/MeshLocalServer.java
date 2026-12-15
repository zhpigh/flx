// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import android.os.Build;
import java.io.BufferedInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/**
 * Embedded lightweight peer discovery & Web Share receiver server inside flx Android.
 * Accepts direct LAN or `adb forward` transfers with one-time PIN and BLAKE3/SHA-256 verification.
 */
public final class MeshLocalServer {
    public interface TransferListener {
        void onFileReceived(String filename, long sizeBytes, String blake3Hex, String sha256Hex, String savedPath);
    }

    private static final int DEFAULT_PORT = 18443;
    private static final int MAX_HEADER_BYTES = 8192;

    private final File receiveDir;
    private final ExecutorService executor = Executors.newCachedThreadPool();
    private volatile ServerSocket serverSocket;
    private volatile boolean running = false;
    private volatile int listenPort = 0;
    private volatile PairingCodec.PairingSession activeSession;
    private volatile File stagedDownloadFile;
    private volatile TransferListener listener;

    public MeshLocalServer(File receiveDir) {
        this.receiveDir = receiveDir;
    }

    public void setListener(TransferListener listener) {
        this.listener = listener;
    }

    public void setStagedDownloadFile(File file) {
        this.stagedDownloadFile = file;
    }

    public synchronized PairingCodec.PairingSession startOrRefresh(int preferredPort) throws Exception {
        if (!running || serverSocket == null || serverSocket.isClosed()) {
            ServerSocket ss = new ServerSocket();
            ss.setReuseAddress(true);
            try {
                ss.bind(new InetSocketAddress("0.0.0.0", preferredPort > 0 ? preferredPort : DEFAULT_PORT));
            } catch (Exception e) {
                ss.bind(new InetSocketAddress("0.0.0.0", 0));
            }
            this.serverSocket = ss;
            this.listenPort = ss.getLocalPort();
            this.running = true;
            executor.submit(this::acceptLoop);
        }
        String ip = PairingCodec.detectLocalIpv4();
        this.activeSession = PairingCodec.createLocalSession(ip, listenPort, 600);
        return this.activeSession;
    }

    public synchronized void stop() {
        running = false;
        if (serverSocket != null) {
            try {
                serverSocket.close();
            } catch (Exception ignored) {
                // Best effort close.
            }
            serverSocket = null;
        }
    }

    public boolean isRunning() {
        return running;
    }

    public int getListenPort() {
        return listenPort;
    }

    public PairingCodec.PairingSession getActiveSession() {
        return activeSession;
    }

    private void acceptLoop() {
        while (running) {
            ServerSocket ss = serverSocket;
            if (ss == null || ss.isClosed()) {
                break;
            }
            try {
                Socket client = ss.accept();
                executor.submit(() -> handleClient(client));
            } catch (Exception e) {
                if (!running) {
                    break;
                }
            }
        }
    }

    private void handleClient(Socket sock) {
        try (Socket s = sock) {
            s.setSoTimeout(15000);
            BufferedInputStream in = new BufferedInputStream(s.getInputStream());
            OutputStream out = s.getOutputStream();

            String head = readHttpHeader(in);
            if (head == null) {
                writeHttp(out, "400 Bad Request", "text/plain", "bad request".getBytes(StandardCharsets.UTF_8), null);
                return;
            }
            String[] lines = head.split("\r\n");
            if (lines.length == 0) {
                return;
            }
            String[] reqParts = lines[0].split(" ");
            String method = reqParts.length > 0 ? reqParts[0] : "";
            String rawPath = reqParts.length > 1 ? reqParts[1] : "/";
            int qIdx = rawPath.indexOf('?');
            String path = qIdx >= 0 ? rawPath.substring(0, qIdx) : rawPath;

            Map<String, String> headers = new HashMap<>();
            for (int i = 1; i < lines.length; i++) {
                int c = lines[i].indexOf(':');
                if (c > 0) {
                    headers.put(lines[i].substring(0, c).trim().toLowerCase(Locale.US), lines[i].substring(c + 1).trim());
                }
            }

            if ("GET".equals(method) && "/flx/discover".equals(path)) {
                handleDiscover(out);
            } else if ("GET".equals(method) && "/".equals(path)) {
                String body = "{\"ok\":true,\"app\":\"flx-android\",\"protocol\":\"web_share\"}";
                writeHttp(out, "200 OK", "application/json", body.getBytes(StandardCharsets.UTF_8), null);
            } else if ("POST".equals(method) && "/upload".equals(path)) {
                handleUpload(in, out, headers);
            } else if ("GET".equals(method) && "/download".equals(path)) {
                handleDownload(out, headers);
            } else {
                writeHttp(out, "404 Not Found", "text/plain", "not found".getBytes(StandardCharsets.UTF_8), null);
            }
        } catch (Exception ignored) {
            // Connection closed or malformed request.
        }
    }

    private void handleDiscover(OutputStream out) throws Exception {
        PairingCodec.PairingSession sess = activeSession;
        JSONObject info = new JSONObject();
        info.put("ok", true);
        info.put("device_name", Build.MANUFACTURER + " " + Build.MODEL);
        info.put("platform", "android");
        info.put("sdk_int", Build.VERSION.SDK_INT);
        info.put("protocol", "web_share");
        info.put("port", listenPort);
        info.put("routing_tag", sess != null ? sess.routingTagHex : "");
        info.put("short_code", sess != null ? sess.shortCode : "");
        writeHttp(out, "200 OK", "application/json", info.toString().getBytes(StandardCharsets.UTF_8), null);
    }

    private void handleUpload(InputStream in, OutputStream out, Map<String, String> headers) throws Exception {
        PairingCodec.PairingSession sess = activeSession;
        String pin = headers.getOrDefault("x-flx-pin", "");
        if (sess != null && !sess.pin.isEmpty() && !sess.pin.equals(pin)) {
            writeHttp(out, "403 Forbidden", "application/json", "{\"ok\":false,\"code\":\"INVALID_PIN\"}".getBytes(StandardCharsets.UTF_8), null);
            return;
        }
        String rawName = headers.getOrDefault("x-flx-filename", "upload.bin");
        String safeName = SovereignTransferClient.sanitizeFilename(rawName);
        int contentLen = Integer.parseInt(headers.getOrDefault("content-length", "0"));
        if (contentLen < 0 || contentLen > 64 * 1024 * 1024) {
            writeHttp(out, "413 Payload Too Large", "text/plain", "invalid length".getBytes(StandardCharsets.UTF_8), null);
            return;
        }
        byte[] data = new byte[contentLen];
        int read = 0;
        while (read < contentLen) {
            int n = in.read(data, read, contentLen - read);
            if (n < 0) {
                writeHttp(out, "400 Bad Request", "text/plain", "truncated".getBytes(StandardCharsets.UTF_8), null);
                return;
            }
            read += n;
        }
        if (!receiveDir.exists()) {
            receiveDir.mkdirs();
        }
        File dest = new File(receiveDir, safeName);
        try (FileOutputStream fos = new FileOutputStream(dest)) {
            fos.write(data);
            fos.getFD().sync();
        }
        String blake3 = Blake3Hasher.hashHex(data);
        String sha256 = Blake3Hasher.sha256Hex(data);
        JSONObject resp = new JSONObject();
        resp.put("ok", true);
        resp.put("rel_path", safeName);
        resp.put("size_bytes", contentLen);
        resp.put("blake3", blake3);
        resp.put("sha256", sha256);
        writeHttp(out, "200 OK", "application/json", resp.toString().getBytes(StandardCharsets.UTF_8), null);
        TransferListener cb = listener;
        if (cb != null) {
            cb.onFileReceived(safeName, contentLen, blake3, sha256, dest.getAbsolutePath());
        }
    }

    private void handleDownload(OutputStream out, Map<String, String> headers) throws Exception {
        PairingCodec.PairingSession sess = activeSession;
        String pin = headers.getOrDefault("x-flx-pin", "");
        if (sess != null && !sess.pin.isEmpty() && !sess.pin.equals(pin)) {
            writeHttp(out, "403 Forbidden", "application/json", "{\"ok\":false,\"code\":\"INVALID_PIN\"}".getBytes(StandardCharsets.UTF_8), null);
            return;
        }
        File file = stagedDownloadFile;
        if (file == null || !file.isFile()) {
            writeHttp(out, "404 Not Found", "text/plain", "no staged file".getBytes(StandardCharsets.UTF_8), null);
            return;
        }
        byte[] bytes;
        try (FileInputStream fis = new FileInputStream(file)) {
            bytes = SovereignTransferClient.readStreamBytes(fis);
        }
        Map<String, String> extra = new HashMap<>();
        extra.put("Content-Disposition", "attachment; filename=\"" + SovereignTransferClient.sanitizeFilename(file.getName()) + "\"");
        extra.put("X-Flx-Blake3", Blake3Hasher.hashHex(bytes));
        extra.put("X-Flx-Sha256", Blake3Hasher.sha256Hex(bytes));
        writeHttp(out, "200 OK", "application/octet-stream", bytes, extra);
    }

    private static String readHttpHeader(InputStream in) throws Exception {
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        int prev3 = 0, prev2 = 0, prev1 = 0;
        while (baos.size() < MAX_HEADER_BYTES) {
            int b = in.read();
            if (b < 0) {
                return null;
            }
            baos.write(b);
            if (prev3 == '\r' && prev2 == '\n' && prev1 == '\r' && b == '\n') {
                return new String(baos.toByteArray(), StandardCharsets.UTF_8);
            }
            prev3 = prev2;
            prev2 = prev1;
            prev1 = b;
        }
        return null;
    }

    private static void writeHttp(OutputStream out, String status, String contentType, byte[] body, Map<String, String> extraHeaders) throws Exception {
        StringBuilder sb = new StringBuilder();
        sb.append("HTTP/1.1 ").append(status).append("\r\n");
        sb.append("Content-Type: ").append(contentType).append("\r\n");
        sb.append("Content-Length: ").append(body.length).append("\r\n");
        sb.append("Cache-Control: no-store\r\n");
        sb.append("Connection: close\r\n");
        if (extraHeaders != null) {
            for (Map.Entry<String, String> e : extraHeaders.entrySet()) {
                sb.append(e.getKey()).append(": ").append(e.getValue()).append("\r\n");
            }
        }
        sb.append("\r\n");
        out.write(sb.toString().getBytes(StandardCharsets.UTF_8));
        out.write(body);
        out.flush();
    }
}
