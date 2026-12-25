// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.qr;

import android.graphics.Bitmap;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * Pure-Java Apache-2.0 ISO/IEC 18004 QR Code decoder (Versions 1..12, EC L/M/Q/H).
 * Decodes directly from:
 * - boolean[][] module matrices (unit tests / roundtrip),
 * - grayscale YUV luminance buffers (live camera2 preview frames), and
 * - Android Bitmaps (gallery QR image picker).
 */
public final class FlxQrDecoder {
    private static final String ALPHANUM = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

    // Valid BCH(15,5) format info lookup (formatBits ^ 0x5412)
    private static final int[] FORMAT_INFO_TABLE = new int[32];
    static {
        for (int data = 0; data < 32; data++) {
            int rem = data;
            for (int i = 0; i < 10; i++) rem = (rem << 1) ^ (((rem >>> 9) & 1) * 0x537);
            FORMAT_INFO_TABLE[data] = ((data << 10) | rem) ^ 0x5412;
        }
    }

    // Complete EC specs for versions 1..12 across all 4 EC levels (index by format ecBits: 0=M, 1=L, 2=H, 3=Q)
    // Entry format: {ecPerBlock, numBlocks}
    private static final int[][][] EC_SPECS = {
        {{10,1}, {7,1},  {17,1}, {13,1}}, // v1
        {{16,1}, {10,1}, {28,1}, {22,1}}, // v2
        {{26,1}, {15,1}, {22,2}, {18,2}}, // v3
        {{18,2}, {20,1}, {16,4}, {26,2}}, // v4
        {{24,2}, {26,1}, {22,4}, {18,4}}, // v5
        {{16,4}, {18,2}, {28,4}, {24,4}}, // v6
        {{18,4}, {20,2}, {26,5}, {18,6}}, // v7
        {{22,4}, {24,2}, {26,6}, {22,6}}, // v8
        {{22,5}, {30,2}, {24,8}, {20,8}}, // v9
        {{26,5}, {18,4}, {28,8}, {24,8}}, // v10
        {{30,5}, {20,4}, {24,11},{28,8}}, // v11
        {{22,8}, {24,4}, {28,11},{26,10}} // v12
    };

    private FlxQrDecoder() { }

    /** Decodes a QR code directly from a grayscale luminance buffer (e.g. camera2 Y plane). */
    public static String decodeLuminance(byte[] luma, int width, int height) {
        if (luma == null || width < 21 || height < 21 || luma.length < width * height) return null;
        // Pass 1: Adaptive local thresholding (best for real camera frames)
        String hit = tryDecodeBits(FlxQrFinder.binarizeAdaptive(luma, width, height), width, height);
        if (hit != null) return hit;
        // Pass 2: Global midpoint thresholding (best for clean digital/screen QR images)
        return tryDecodeBits(FlxQrFinder.binarizeGlobal(luma, width, height), width, height);
    }

    /** Decodes a QR code from an Android Bitmap (automatically downscales very large gallery images). */
    public static String decodeBitmap(Bitmap src) {
        if (src == null || src.getWidth() < 21 || src.getHeight() < 21) return null;
        Bitmap bmp = src;
        int maxSide = Math.max(src.getWidth(), src.getHeight());
        if (maxSide > 1024) {
            float scale = 1024f / maxSide;
            bmp = Bitmap.createScaledBitmap(
                src, Math.max(21, Math.round(src.getWidth() * scale)),
                Math.max(21, Math.round(src.getHeight() * scale)), true
            );
        }
        int w = bmp.getWidth();
        int h = bmp.getHeight();
        int[] px = new int[w * h];
        bmp.getPixels(px, 0, w, 0, 0, w, h);
        byte[] luma = new byte[w * h];
        for (int i = 0; i < px.length; i++) {
            int c = px[i];
            int r = (c >>> 16) & 0xFF;
            int g = (c >>> 8) & 0xFF;
            int b = c & 0xFF;
            luma[i] = (byte) ((r * 77 + g * 150 + b * 29) >>> 8);
        }
        String res = decodeLuminance(luma, w, h);
        if (bmp != src) bmp.recycle();
        return res;
    }

    private static String tryDecodeBits(boolean[] bits, int width, int height) {
        List<boolean[][]> grids = FlxQrFinder.detectAndSample(bits, width, height);
        for (boolean[][] g : grids) {
            String s = decodeMatrix(g);
            if (s != null) return s;
        }
        return null;
    }

    /** Decodes a raw NxN QR module matrix (`true` = dark). Tries normal + rotated orientations if needed. */
    public static String decodeMatrix(boolean[][] matrix) {
        if (matrix == null || matrix.length < 21 || matrix.length > 65 || (matrix.length - 17) % 4 != 0) return null;
        String direct = decodeOriented(matrix);
        if (direct != null) return direct;
        // Try 90/180/270 rotations in case finder ordering flipped on skewed images
        boolean[][] rot = matrix;
        for (int r = 0; r < 3; r++) {
            rot = rotate90(rot);
            String hit = decodeOriented(rot);
            if (hit != null) return hit;
        }
        return null;
    }

    private static String decodeOriented(boolean[][] m) {
        int sz = m.length;
        int version = (sz - 17) / 4;
        if (version < 1 || version > EC_SPECS.length) return null;

        int fmt = readFormatInfo(m);
        if (fmt < 0) return null;
        int ecBits = (fmt >>> 3) & 0x3; // 0=M, 1=L, 2=H, 3=Q
        int mask = fmt & 0x7;

        boolean[][] funcMask = buildFunctionMask(version);
        int totalCw = FlxQrEncoder.VER_SPEC[version - 1][0];
        byte[] rawCodewords = readCodewords(m, funcMask, mask, totalCw);

        int ecPerBlock = EC_SPECS[version - 1][ecBits][0];
        int numBlocks = EC_SPECS[version - 1][ecBits][1];
        byte[] correctedData = deinterleaveAndCorrect(rawCodewords, numBlocks, ecPerBlock);
        if (correctedData == null) return null;
        return parseDataSegments(correctedData, version);
    }

    private static int readFormatInfo(boolean[][] m) {
        int sz = m.length;
        int f1 = 0;
        for (int i = 0; i <= 5; i++) f1 = (f1 << 1) | (m[8][i] ? 1 : 0);
        f1 = (f1 << 1) | (m[8][7] ? 1 : 0);
        f1 = (f1 << 1) | (m[8][8] ? 1 : 0);
        f1 = (f1 << 1) | (m[7][8] ? 1 : 0);
        for (int i = 5; i >= 0; i--) f1 = (f1 << 1) | (m[i][8] ? 1 : 0);

        int f2 = 0;
        for (int i = sz - 1; i >= sz - 7; i--) f2 = (f2 << 1) | (m[i][8] ? 1 : 0);
        for (int i = sz - 8; i < sz; i++) f2 = (f2 << 1) | (m[8][i] ? 1 : 0);

        int bestIdx = -1;
        int bestDist = 4; // BCH(15,5) corrects up to 3 bit errors
        for (int i = 0; i < 32; i++) {
            int d1 = Integer.bitCount(f1 ^ FORMAT_INFO_TABLE[i]);
            if (d1 < bestDist) { bestDist = d1; bestIdx = i; }
            int d2 = Integer.bitCount(f2 ^ FORMAT_INFO_TABLE[i]);
            if (d2 < bestDist) { bestDist = d2; bestIdx = i; }
        }
        return bestIdx;
    }

    private static boolean[][] buildFunctionMask(int version) {
        int sz = 17 + 4 * version;
        boolean[][] f = new boolean[sz][sz];
        for (int i = 0; i < sz; i++) { f[6][i] = true; f[i][6] = true; }
        markRect(f, 0, 0, 9, 9);
        markRect(f, sz - 8, 0, 8, 9);
        markRect(f, 0, sz - 8, 9, 8);
        int[] ap = FlxQrEncoder.ALIGN_POS[version - 1];
        for (int ay : ap) {
            for (int ax : ap) {
                if ((ax <= 8 && ay <= 8) || (ax >= sz - 9 && ay <= 8) || (ax <= 8 && ay >= sz - 9)) continue;
                markRect(f, ax - 2, ay - 2, 5, 5);
            }
        }
        if (version >= 7) {
            markRect(f, sz - 11, 0, 3, 6);
            markRect(f, 0, sz - 11, 6, 3);
        }
        return f;
    }

    private static void markRect(boolean[][] f, int x0, int y0, int w, int h) {
        int sz = f.length;
        for (int y = Math.max(0, y0); y < Math.min(sz, y0 + h); y++) {
            for (int x = Math.max(0, x0); x < Math.min(sz, x0 + w); x++) f[y][x] = true;
        }
    }

    private static byte[] readCodewords(boolean[][] m, boolean[][] f, int mask, int totalCw) {
        int sz = m.length;
        byte[] out = new byte[totalCw];
        int cwIdx = 0;
        int curByte = 0;
        int bitCount = 0;
        for (int right = sz - 1; right >= 1 && cwIdx < totalCw; right -= 2) {
            if (right == 6) right = 5;
            boolean upward = (((sz - 1 - right) / 2) & 1) == 0;
            for (int step = 0; step < sz && cwIdx < totalCw; step++) {
                int y = upward ? (sz - 1 - step) : step;
                for (int j = 0; j < 2 && cwIdx < totalCw; j++) {
                    int x = right - j;
                    if (!f[y][x]) {
                        boolean bit = m[y][x] ^ FlxQrEncoder.maskBit(mask, x, y);
                        curByte = (curByte << 1) | (bit ? 1 : 0);
                        bitCount++;
                        if (bitCount == 8) {
                            out[cwIdx++] = (byte) curByte;
                            curByte = 0;
                            bitCount = 0;
                        }
                    }
                }
            }
        }
        return out;
    }

    private static byte[] deinterleaveAndCorrect(byte[] raw, int numBlocks, int ecPerBlock) {
        int totalData = raw.length - numBlocks * ecPerBlock;
        if (totalData <= 0) return null;
        int shortData = totalData / numBlocks;
        int numLong = totalData % numBlocks;
        int numShort = numBlocks - numLong;

        int[][] blocks = new int[numBlocks][];
        int[] dataLens = new int[numBlocks];
        for (int b = 0; b < numBlocks; b++) {
            dataLens[b] = shortData + (b >= numShort ? 1 : 0);
            blocks[b] = new int[dataLens[b] + ecPerBlock];
        }

        int pos = 0;
        int maxData = shortData + (numLong > 0 ? 1 : 0);
        for (int i = 0; i < maxData; i++) {
            for (int b = 0; b < numBlocks; b++) {
                if (i < dataLens[b]) blocks[b][i] = raw[pos++] & 0xFF;
            }
        }
        for (int i = 0; i < ecPerBlock; i++) {
            for (int b = 0; b < numBlocks; b++) {
                blocks[b][dataLens[b] + i] = raw[pos++] & 0xFF;
            }
        }

        ByteArrayOutputStream out = new ByteArrayOutputStream(totalData);
        for (int b = 0; b < numBlocks; b++) {
            if (!FlxQrGf256.rsDecode(blocks[b], ecPerBlock)) return null;
            for (int i = 0; i < dataLens[b]; i++) out.write(blocks[b][i]);
        }
        return out.toByteArray();
    }

    private static String parseDataSegments(byte[] data, int version) {
        BitReader br = new BitReader(data);
        ByteArrayOutputStream rawBytes = new ByteArrayOutputStream();
        while (br.remaining() >= 4) {
            int mode = br.read(4);
            if (mode == 0) break; // Terminator
            if (mode == 7) { // ECI assignment (skip assignment number)
                if (br.remaining() < 8) return null;
                int first = br.read(8);
                if ((first & 0x80) != 0) {
                    if ((first & 0x40) == 0) br.read(8);
                    else br.read(16);
                }
            } else if (mode == 4) { // Byte mode
                int count = br.read(version <= 9 ? 8 : 16);
                if (count < 0 || br.remaining() < count * 8) return null;
                for (int i = 0; i < count; i++) rawBytes.write(br.read(8));
            } else if (mode == 2) { // Alphanumeric mode
                int count = br.read(version <= 9 ? 9 : 11);
                if (count < 0) return null;
                while (count >= 2) {
                    if (br.remaining() < 11) return null;
                    int v = br.read(11);
                    if (v / 45 >= ALPHANUM.length() || v % 45 >= ALPHANUM.length()) return null;
                    rawBytes.write(ALPHANUM.charAt(v / 45));
                    rawBytes.write(ALPHANUM.charAt(v % 45));
                    count -= 2;
                }
                if (count == 1) {
                    if (br.remaining() < 6) return null;
                    int v = br.read(6);
                    if (v >= ALPHANUM.length()) return null;
                    rawBytes.write(ALPHANUM.charAt(v));
                }
            } else if (mode == 1) { // Numeric mode
                int count = br.read(version <= 9 ? 10 : 12);
                if (count < 0) return null;
                while (count >= 3) {
                    if (br.remaining() < 10) return null;
                    int v = br.read(10);
                    if (v >= 1000) return null;
                    rawBytes.write('0' + (v / 100));
                    rawBytes.write('0' + ((v / 10) % 10));
                    rawBytes.write('0' + (v % 10));
                    count -= 3;
                }
                if (count == 2) {
                    if (br.remaining() < 7) return null;
                    int v = br.read(7);
                    if (v >= 100) return null;
                    rawBytes.write('0' + (v / 10));
                    rawBytes.write('0' + (v % 10));
                } else if (count == 1) {
                    if (br.remaining() < 4) return null;
                    int v = br.read(4);
                    if (v >= 10) return null;
                    rawBytes.write('0' + v);
                }
            } else {
                return null;
            }
        }
        return rawBytes.size() == 0 ? null : new String(rawBytes.toByteArray(), StandardCharsets.UTF_8);
    }

    private static boolean[][] rotate90(boolean[][] m) {
        int n = m.length;
        boolean[][] r = new boolean[n][n];
        for (int y = 0; y < n; y++) for (int x = 0; x < n; x++) r[x][n - 1 - y] = m[y][x];
        return r;
    }

    private static final class BitReader {
        private final byte[] data;
        private int bitPos = 0;

        BitReader(byte[] data) { this.data = data; }
        int remaining() { return data.length * 8 - bitPos; }

        int read(int n) {
            if (n > remaining()) return -1;
            int v = 0;
            for (int i = 0; i < n; i++) {
                int b = (data[bitPos >>> 3] >>> (7 - (bitPos & 7))) & 1;
                v = (v << 1) | b;
                bitPos++;
            }
            return v;
        }
    }
}
