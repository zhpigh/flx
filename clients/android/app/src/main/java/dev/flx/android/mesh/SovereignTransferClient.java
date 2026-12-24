// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;

/**
 * Peer discovery and Web Share HTTP/1.1 transfer client (`GET /flx/discover`,
 * `GET /download`, `POST /upload`, `X-Flx-Pin`, BLAKE3 + SHA-256 verification).
 */
public final class SovereignTransferClient {
    public static final class DiscoveryResult {
        public final boolean reachable;
        public final String peerName;
        public final String endpoint;
        public final String protocol;
        public final int rttMs;
        public final String detail;

        public DiscoveryResult(boolean reachable, String peerName, String endpoint, String protocol, int rttMs, String detail) {
            this.reachable = reachable;
            this.peerName = peerName;
            this.endpoint = endpoint;
            this.protocol = protocol;
            this.rttMs = rttMs;
            this.detail = detail;
        }
    }

    public static final class TransferOutcome {
        public final boolean ok;
        public final String filename;
        public final long sizeBytes;
        public final String blake3Hex;
        public final String sha256Hex;
        public final String protocol;
        public final String savedPath;
        public final String message;

        public TransferOutcome(
            boolean ok,
            String filename,
            long sizeBytes,
            String blake3Hex,
            String sha256Hex,
            String protocol,
            String savedPath,
            String message
        ) {
            this.ok = ok;
            this.filename = filename;
            this.sizeBytes = sizeBytes;
            this.blake3Hex = blake3Hex;
            this.sha256Hex = sha256Hex;
            this.protocol = protocol;
            this.savedPath = savedPath;
            this.message = message;
        }
    }

    public static DiscoveryResult probePeer(String host, int port) {
        long t0 = System.nanoTime();
        HttpURLConnection conn = null;
        try {
            URL url = new URL("http://" + host + ":" + port + "/flx/discover");
            conn = (HttpURLConnection) url.openConnection();
            conn.setConnectTimeout(3000);
            conn.setReadTimeout(3000);
            int code = conn.getResponseCode();
            int rtt = (int) Math.max(1L, (System.nanoTime() - t0) / 1_000_000L);
            if (code == 200) {
                String body = readStreamString(conn.getInputStream());
                JSONObject json = new JSONObject(body);
                String name = json.optString("device_name", host + ":" + port);
                String proto = json.optString("protocol", "web_share+fxt1");
                return new DiscoveryResult(true, name, host + ":" + port, proto, rtt, "HTTP discover OK");
            }
            if (code > 0) {
                return new DiscoveryResult(true, host + ":" + port, host + ":" + port, "web_share", rtt, "HTTP " + code);
            }
        } catch (Exception ignored) {
            // Fall through to raw TCP probe.
        } finally {
            if (conn != null) {
                conn.disconnect();
            }
        }
        long t1 = System.nanoTime();
        try (Socket s = new Socket()) {
            s.connect(new InetSocketAddress(host, port), 3000);
            int rtt = (int) Math.max(1L, (System.nanoTime() - t1) / 1_000_000L);
            return new DiscoveryResult(true, host + ":" + port, host + ":" + port, "sovereign.transfer.v1", rtt, "TCP reachable");
        } catch (Exception e) {
            return new DiscoveryResult(false, host + ":" + port, host + ":" + port, "none", -1, e.getMessage());
        }
    }

    public static TransferOutcome uploadWebShare(String host, int port, String pin, String filename, byte[] data) throws Exception {
        String safeName = sanitizeFilename(filename);
        String localBlake3 = Blake3Hasher.hashHex(data);
        String localSha256 = Blake3Hasher.sha256Hex(data);
        URL url = new URL("http://" + host + ":" + port + "/upload");
        HttpURLConnection conn = (HttpURLConnection) url.openConnection();
        try {
            conn.setRequestMethod("POST");
            conn.setDoOutput(true);
            conn.setConnectTimeout(5000);
            conn.setReadTimeout(20000);
            conn.setFixedLengthStreamingMode(data.length);
            conn.setRequestProperty("Content-Type", "application/octet-stream");
            conn.setRequestProperty("X-Flx-Pin", pin == null ? "" : pin);
            conn.setRequestProperty("X-Flx-Filename", safeName);
            conn.setRequestProperty("X-Flx-Blake3", localBlake3);
            try (OutputStream os = conn.getOutputStream()) {
                os.write(data);
                os.flush();
            }
            int code = conn.getResponseCode();
            InputStream is = code >= 200 && code < 300 ? conn.getInputStream() : conn.getErrorStream();
            String resp = is == null ? "" : readStreamString(is);
            if (code != 200) {
                return new TransferOutcome(false, safeName, data.length, localBlake3, localSha256, "web_share", "", "HTTP " + code + ": " + resp);
            }
            JSONObject obj = new JSONObject(resp);
            String remoteBlake3 = obj.optString("blake3", "");
            boolean matched = obj.optBoolean("ok", false)
                && (remoteBlake3.isEmpty() || localBlake3.equalsIgnoreCase(remoteBlake3));
            return new TransferOutcome(
                matched, safeName, data.length, localBlake3, localSha256,
                "web_share", "", matched ? "BLAKE3 verified" : "BLAKE3 mismatch"
            );
        } finally {
            conn.disconnect();
        }
    }

    public static TransferOutcome downloadWebShare(String host, int port, String pin, File destDir) throws Exception {
        URL url = new URL("http://" + host + ":" + port + "/download");
        HttpURLConnection conn = (HttpURLConnection) url.openConnection();
        try {
            conn.setRequestMethod("GET");
            conn.setConnectTimeout(5000);
            conn.setReadTimeout(20000);
            conn.setRequestProperty("X-Flx-Pin", pin == null ? "" : pin);
            int code = conn.getResponseCode();
            if (code != 200) {
                InputStream err = conn.getErrorStream();
                String msg = err == null ? "" : readStreamString(err);
                return new TransferOutcome(false, "", 0L, "", "", "web_share", "", "HTTP " + code + ": " + msg);
            }
            String filename = extractDispositionFilename(conn.getHeaderField("Content-Disposition"));
            String expectedBlake3 = conn.getHeaderField("X-Flx-Blake3");
            String expectedSha256 = conn.getHeaderField("X-Flx-Sha256");
            byte[] payload = readStreamBytes(conn.getInputStream());
            String actualBlake3 = Blake3Hasher.hashHex(payload);
            String actualSha256 = Blake3Hasher.sha256Hex(payload);

            boolean hashOk = true;
            if (expectedBlake3 != null && !expectedBlake3.isEmpty() && !expectedBlake3.equalsIgnoreCase(actualBlake3)) {
                hashOk = false;
            }
            if (expectedSha256 != null && !expectedSha256.isEmpty() && !expectedSha256.equalsIgnoreCase(actualSha256)) {
                hashOk = false;
            }
            if (!destDir.exists()) {
                destDir.mkdirs();
            }
            File outFile = new File(destDir, filename);
            try (FileOutputStream fos = new FileOutputStream(outFile)) {
                fos.write(payload);
                fos.getFD().sync();
            }
            return new TransferOutcome(
                hashOk, filename, payload.length, actualBlake3, actualSha256,
                "web_share", outFile.getAbsolutePath(), hashOk ? "BLAKE3+SHA256 verified" : "Integrity mismatch"
            );
        } finally {
            conn.disconnect();
        }
    }

    public static String sanitizeFilename(String raw) {
        if (raw == null || raw.trim().isEmpty()) {
            return "flx-transfer.bin";
        }
        String base = raw.replace('\\', '/');
        int idx = base.lastIndexOf('/');
        if (idx >= 0) {
            base = base.substring(idx + 1);
        }
        String cleaned = base.replaceAll("[^A-Za-z0-9._-]", "_");
        if (cleaned.isEmpty() || ".".equals(cleaned) || "..".equals(cleaned)) {
            return "flx-transfer.bin";
        }
        return cleaned;
    }

    private static String extractDispositionFilename(String header) {
        if (header != null) {
            int idx = header.indexOf("filename=");
            if (idx >= 0) {
                String v = header.substring(idx + "filename=".length()).trim();
                if (v.startsWith("\"")) {
                    int end = v.indexOf('"', 1);
                    if (end > 1) {
                        return sanitizeFilename(v.substring(1, end));
                    }
                }
                return sanitizeFilename(v);
            }
        }
        return "flx-received-" + (System.currentTimeMillis() % 100000) + ".bin";
    }

    private static String readStreamString(InputStream is) throws Exception {
        return new String(readStreamBytes(is), StandardCharsets.UTF_8);
    }

    public static byte[] readStreamBytes(InputStream is) throws Exception {
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        byte[] buf = new byte[16384];
        int n;
        while ((n = is.read(buf)) != -1) {
            baos.write(buf, 0, n);
        }
        return baos.toByteArray();
    }
}
