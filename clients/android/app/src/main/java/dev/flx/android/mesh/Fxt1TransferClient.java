// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.UUID;

/**
 * Binary framed client for `sovereign.transfer.v1` (`FXT1` wire magic + BLAKE3 chunk hashes),
 * wire-compatible with `crates/flx-mesh/src/transfer/wire.rs`.
 */
public final class Fxt1TransferClient {
    private static final byte[] WIRE_MAGIC = {'F', 'X', 'T', '1'};
    private static final byte FRAME_OFFER = 0x01;
    private static final byte FRAME_RESUME_PLAN = 0x02;
    private static final byte FRAME_CHUNK_SLICE = 0x03;
    private static final byte FRAME_CHUNK_ACK = 0x04;
    private static final byte FRAME_FINALIZE = 0x05;
    private static final byte FRAME_COMPLETE = 0x06;
    private static final byte FRAME_ERROR = 0x07;
    private static final byte FRAME_HASH_BATCH = 0x08;
    private static final int CHUNK_BYTES = 2 * 1024 * 1024;
    private static final int SLICE_BYTES = 256 * 1024;

    public static SovereignTransferClient.TransferOutcome sendFile(
        String host,
        int port,
        String filename,
        byte[] data
    ) throws Exception {
        String safeName = SovereignTransferClient.sanitizeFilename(filename);
        String tid = "and-" + UUID.randomUUID().toString().replace("-", "").substring(0, 12);
        int chunkCount = Math.max(1, (data.length + CHUNK_BYTES - 1) / CHUNK_BYTES);
        byte[][] chunkHashes = new byte[chunkCount][32];
        for (int i = 0; i < chunkCount; i++) {
            int off = i * CHUNK_BYTES;
            int len = Math.min(CHUNK_BYTES, data.length - off);
            Blake3Hasher h = new Blake3Hasher();
            if (len > 0) {
                h.update(data, off, len);
            }
            chunkHashes[i] = h.finalizeBytes();
        }
        String fileBlake3 = Blake3Hasher.hashHex(data);
        String fileSha256 = Blake3Hasher.sha256Hex(data);

        String safeJsonName = escapeJson(safeName);
        String offerJson = "{\"manifest\":{\"version\":1,\"transfer_id\":\"" + tid
            + "\",\"total_bytes\":" + data.length
            + ",\"chunk_size\":" + CHUNK_BYTES
            + ",\"chunk_count\":" + chunkCount
            + ",\"blake3_root\":\"" + fileBlake3
            + "\",\"files\":[{\"rel_path\":\"" + safeJsonName
            + "\",\"size_bytes\":" + data.length
            + ",\"chunk_offset\":0,\"chunk_count\":" + chunkCount
            + ",\"file_blake3\":\"" + fileBlake3 + "\"}]}}";

        try (Socket sock = new Socket()) {
            sock.connect(new InetSocketAddress(host, port), 5000);
            sock.setSoTimeout(15000);
            DataOutputStream out = new DataOutputStream(sock.getOutputStream());
            DataInputStream in = new DataInputStream(sock.getInputStream());

            writeFrame(out, FRAME_OFFER, offerJson.getBytes(StandardCharsets.UTF_8));
            ByteBuffer hb = ByteBuffer.allocate(8 + chunkCount * 32);
            hb.putInt(0);
            hb.putInt(chunkCount);
            for (byte[] ch : chunkHashes) {
                hb.put(ch);
            }
            writeFrame(out, FRAME_HASH_BATCH, hb.array());

            byte[] resp = readFrameExpect(in, FRAME_RESUME_PLAN);
            if (resp == null) {
                return failOutcome(safeName, data.length, fileBlake3, fileSha256, "Offer rejected");
            }
            byte[] tidBytes = tid.getBytes(StandardCharsets.UTF_8);
            for (int c = 0; c < chunkCount; c++) {
                int cStart = c * CHUNK_BYTES;
                int cLen = Math.min(CHUNK_BYTES, data.length - cStart);
                int sliceOff = 0;
                do {
                    int sLen = Math.min(SLICE_BYTES, cLen - sliceOff);
                    boolean isLast = (sliceOff + sLen) >= cLen;
                    ByteBuffer sb = ByteBuffer.allocate(2 + tidBytes.length + 9 + sLen);
                    sb.putShort((short) tidBytes.length);
                    sb.put(tidBytes);
                    sb.putInt(c);
                    sb.putInt(sliceOff);
                    sb.put((byte) (isLast ? 1 : 0));
                    if (sLen > 0) {
                        sb.put(data, cStart + sliceOff, sLen);
                    }
                    writeFrame(out, FRAME_CHUNK_SLICE, sb.array());
                    sliceOff += sLen;
                } while (sliceOff < cLen);

                byte[] ack = readFrameExpect(in, FRAME_CHUNK_ACK);
                if (ack == null || ack.length < 5 || ack[4] != 1) {
                    return failOutcome(safeName, data.length, fileBlake3, fileSha256, "Chunk ACK failed");
                }
            }
            writeFrame(out, FRAME_FINALIZE, tidBytes);
            byte[] complete = readFrameExpect(in, FRAME_COMPLETE);
            if (complete == null) {
                return failOutcome(safeName, data.length, fileBlake3, fileSha256, "Finalize failed");
            }
            String completeJson = new String(complete, StandardCharsets.UTF_8);
            String remoteRoot = extractJsonString(completeJson, "blake3_root");
            boolean ok = fileBlake3.equalsIgnoreCase(remoteRoot);
            return new SovereignTransferClient.TransferOutcome(
                ok, safeName, data.length, fileBlake3, fileSha256,
                "sovereign.transfer.v1", "", ok ? "FXT1 BLAKE3 verified" : "Root mismatch"
            );
        }
    }

    private static String escapeJson(String s) {
        return s.replace("\\", "\\\\").replace("\"", "\\\"");
    }

    private static String extractJsonString(String json, String key) {
        String needle = "\"" + key + "\"";
        int idx = json.indexOf(needle);
        if (idx < 0) return "";
        int colon = json.indexOf(':', idx + needle.length());
        if (colon < 0) return "";
        int q1 = json.indexOf('"', colon + 1);
        if (q1 < 0) return "";
        int q2 = json.indexOf('"', q1 + 1);
        return q2 > q1 ? json.substring(q1 + 1, q2) : "";
    }

    private static SovereignTransferClient.TransferOutcome failOutcome(
        String name, long len, String b3, String sha, String msg
    ) {
        return new SovereignTransferClient.TransferOutcome(false, name, len, b3, sha, "sovereign.transfer.v1", "", msg);
    }

    private static void writeFrame(DataOutputStream out, byte ftype, byte[] payload) throws Exception {
        out.write(WIRE_MAGIC);
        out.writeByte(ftype);
        out.writeInt(payload.length);
        out.write(payload);
        out.flush();
    }

    private static byte[] readFrameExpect(DataInputStream in, byte expectedType) throws Exception {
        byte[] magic = new byte[4];
        in.readFully(magic);
        for (int i = 0; i < 4; i++) {
            if (magic[i] != WIRE_MAGIC[i]) {
                throw new IllegalStateException("Bad FXT1 magic");
            }
        }
        byte ftype = in.readByte();
        int len = in.readInt();
        if (len < 0 || len > 512 * 1024) {
            throw new IllegalStateException("Frame length out of bounds");
        }
        byte[] body = new byte[len];
        in.readFully(body);
        if (ftype == FRAME_ERROR || ftype != expectedType) {
            return null;
        }
        return body;
    }
}
