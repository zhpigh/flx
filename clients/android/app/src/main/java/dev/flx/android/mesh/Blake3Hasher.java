// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.mesh;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;

/**
 * Pure-Java BLAKE3 (standard 256-bit output, multi-chunk Merkle tree) and SHA-256 helpers.
 * Matches Rust `blake3::Hasher` byte-for-byte for `sovereign.transfer.v1` and Web Share.
 */
public final class Blake3Hasher {
    private static final int OUT_LEN = 32;
    private static final int BLOCK_LEN = 64;
    private static final int CHUNK_LEN = 1024;

    private static final int CHUNK_START = 1;
    private static final int CHUNK_END = 2;
    private static final int PARENT = 4;
    private static final int ROOT = 8;

    private static final int[] IV = {
        0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
        0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19
    };

    private static final int[] MSG_PERM = {
        2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8
    };

    private final int[][] cvStack = new int[54][8];
    private int cvStackLen = 0;

    private final int[] chunkCv = Arrays.copyOf(IV, 8);
    private long chunkCounter = 0;
    private final byte[] block = new byte[BLOCK_LEN];
    private int blockLen = 0;
    private int blocksCompressed = 0;

    public void update(byte[] input, int offset, int length) {
        int pos = offset;
        int end = offset + length;
        while (pos < end) {
            if (chunkBytes() == CHUNK_LEN) {
                int[] cv = chunkOutput().chainingValue();
                long totalChunks = chunkCounter + 1;
                addChunkChainingValue(cv, totalChunks);
                System.arraycopy(IV, 0, chunkCv, 0, 8);
                chunkCounter = totalChunks;
                blockLen = 0;
                blocksCompressed = 0;
            }
            int want = CHUNK_LEN - chunkBytes();
            int take = Math.min(want, end - pos);
            updateChunk(input, pos, take);
            pos += take;
        }
    }

    public void update(byte[] input) {
        update(input, 0, input.length);
    }

    public byte[] finalizeBytes() {
        Output output = chunkOutput();
        int parentRemaining = cvStackLen;
        while (parentRemaining > 0) {
            parentRemaining--;
            output = parentOutput(cvStack[parentRemaining], output.chainingValue());
        }
        return output.rootOutputBytes();
    }

    public String finalizeHex() {
        return toHex(finalizeBytes());
    }

    public static byte[] hash(byte[] data) {
        Blake3Hasher h = new Blake3Hasher();
        h.update(data, 0, data.length);
        return h.finalizeBytes();
    }

    public static String hashHex(byte[] data) {
        return toHex(hash(data));
    }

    public static byte[] sha256(byte[]... parts) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            for (byte[] part : parts) {
                md.update(part);
            }
            return md.digest();
        } catch (Exception e) {
            throw new IllegalStateException("SHA-256 unavailable", e);
        }
    }

    public static String sha256Hex(byte[] data) {
        return toHex(sha256(data));
    }

    public static byte[] domainSha256(String prefix, byte[] data) {
        return sha256(prefix.getBytes(StandardCharsets.UTF_8), data);
    }

    public static String toHex(byte[] bytes) {
        final char[] digits = "0123456789abcdef".toCharArray();
        char[] out = new char[bytes.length * 2];
        for (int i = 0; i < bytes.length; i++) {
            int v = bytes[i] & 0xFF;
            out[i * 2] = digits[v >>> 4];
            out[i * 2 + 1] = digits[v & 0x0F];
        }
        return new String(out);
    }

    public static byte[] fromHex(String hex) {
        if (hex == null || (hex.length() & 1) != 0) {
            return null;
        }
        int len = hex.length() / 2;
        byte[] out = new byte[len];
        for (int i = 0; i < len; i++) {
            int hi = Character.digit(hex.charAt(i * 2), 16);
            int lo = Character.digit(hex.charAt(i * 2 + 1), 16);
            if (hi < 0 || lo < 0) {
                return null;
            }
            out[i] = (byte) ((hi << 4) | lo);
        }
        return out;
    }

    private int chunkBytes() {
        return blocksCompressed * BLOCK_LEN + blockLen;
    }

    private void updateChunk(byte[] input, int offset, int length) {
        int pos = offset;
        int end = offset + length;
        while (pos < end) {
            if (blockLen == BLOCK_LEN) {
                int[] words = wordsFromLeBytes(block, 0, BLOCK_LEN);
                int flags = (blocksCompressed == 0) ? CHUNK_START : 0;
                int[] out = compress(chunkCv, words, chunkCounter, BLOCK_LEN, flags);
                System.arraycopy(out, 0, chunkCv, 0, 8);
                blocksCompressed++;
                Arrays.fill(block, (byte) 0);
                blockLen = 0;
            }
            int take = Math.min(BLOCK_LEN - blockLen, end - pos);
            System.arraycopy(input, pos, block, blockLen, take);
            blockLen += take;
            pos += take;
        }
    }

    private Output chunkOutput() {
        byte[] padded = new byte[BLOCK_LEN];
        System.arraycopy(block, 0, padded, 0, blockLen);
        int flags = CHUNK_END | ((blocksCompressed == 0) ? CHUNK_START : 0);
        return new Output(Arrays.copyOf(chunkCv, 8), wordsFromLeBytes(padded, 0, BLOCK_LEN), chunkCounter, blockLen, flags);
    }

    private void addChunkChainingValue(int[] newCv, long totalChunks) {
        int[] cv = newCv;
        long tc = totalChunks;
        while ((tc & 1L) == 0L) {
            cv = parentOutput(cvStack[--cvStackLen], cv).chainingValue();
            tc >>>= 1;
        }
        System.arraycopy(cv, 0, cvStack[cvStackLen++], 0, 8);
    }

    private static Output parentOutput(int[] leftCv, int[] rightCv) {
        int[] blockWords = new int[16];
        System.arraycopy(leftCv, 0, blockWords, 0, 8);
        System.arraycopy(rightCv, 0, blockWords, 8, 8);
        return new Output(Arrays.copyOf(IV, 8), blockWords, 0L, BLOCK_LEN, PARENT);
    }

    private static final class Output {
        final int[] inputCv;
        final int[] blockWords;
        final long counter;
        final int blockLen;
        final int flags;

        Output(int[] inputCv, int[] blockWords, long counter, int blockLen, int flags) {
            this.inputCv = inputCv;
            this.blockWords = blockWords;
            this.counter = counter;
            this.blockLen = blockLen;
            this.flags = flags;
        }

        int[] chainingValue() {
            int[] full = compress(inputCv, blockWords, counter, blockLen, flags);
            return Arrays.copyOf(full, 8);
        }

        byte[] rootOutputBytes() {
            int[] words = compress(inputCv, blockWords, 0L, blockLen, flags | ROOT);
            byte[] out = new byte[OUT_LEN];
            for (int i = 0; i < 8; i++) {
                int w = words[i];
                out[i * 4] = (byte) w;
                out[i * 4 + 1] = (byte) (w >>> 8);
                out[i * 4 + 2] = (byte) (w >>> 16);
                out[i * 4 + 3] = (byte) (w >>> 24);
            }
            return out;
        }
    }

    private static int[] wordsFromLeBytes(byte[] src, int off, int len) {
        int[] words = new int[16];
        for (int i = 0; i < len / 4; i++) {
            int p = off + i * 4;
            words[i] = (src[p] & 0xFF)
                | ((src[p + 1] & 0xFF) << 8)
                | ((src[p + 2] & 0xFF) << 16)
                | ((src[p + 3] & 0xFF) << 24);
        }
        return words;
    }

    private static int[] compress(int[] cv, int[] blockWords, long counter, int blockLen, int flags) {
        int[] st = {
            cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
            IV[0], IV[1], IV[2], IV[3],
            (int) counter, (int) (counter >>> 32), blockLen, flags
        };
        int[] m = Arrays.copyOf(blockWords, 16);
        for (int r = 0; r < 7; r++) {
            g(st, 0, 4, 8, 12, m[0], m[1]);
            g(st, 1, 5, 9, 13, m[2], m[3]);
            g(st, 2, 6, 10, 14, m[4], m[5]);
            g(st, 3, 7, 11, 15, m[6], m[7]);
            g(st, 0, 5, 10, 15, m[8], m[9]);
            g(st, 1, 6, 11, 12, m[10], m[11]);
            g(st, 2, 7, 8, 13, m[12], m[13]);
            g(st, 3, 4, 9, 14, m[14], m[15]);
            if (r < 6) {
                int[] next = new int[16];
                for (int i = 0; i < 16; i++) {
                    next[i] = m[MSG_PERM[i]];
                }
                m = next;
            }
        }
        for (int i = 0; i < 8; i++) {
            st[i] ^= st[i + 8];
            st[i + 8] ^= cv[i];
        }
        return st;
    }

    private static void g(int[] st, int a, int b, int c, int d, int mx, int my) {
        st[a] = st[a] + st[b] + mx;
        st[d] = Integer.rotateRight(st[d] ^ st[a], 16);
        st[c] = st[c] + st[d];
        st[b] = Integer.rotateRight(st[b] ^ st[c], 12);
        st[a] = st[a] + st[b] + my;
        st[d] = Integer.rotateRight(st[d] ^ st[a], 8);
        st[c] = st[c] + st[d];
        st[b] = Integer.rotateRight(st[b] ^ st[c], 7);
    }
}
