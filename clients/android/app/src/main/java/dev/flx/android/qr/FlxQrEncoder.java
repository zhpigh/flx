// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.qr;

import android.graphics.Bitmap;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Pure-Java Apache-2.0 ISO/IEC 18004 QR Code encoder (Versions 1..12, Byte mode, EC-M / EC-L).
 * Zero external dependencies; works on host JVM (`encodeMatrix`) and Android (`renderBitmap`).
 */
public final class FlxQrEncoder {
    // EC levels: 0=L (format bits 01), 1=M (format bits 00)
    public static final int EC_L = 0;
    public static final int EC_M = 1;

    // Alignment pattern center coordinates for versions 1..12
    static final int[][] ALIGN_POS = {
        {}, {6, 18}, {6, 22}, {6, 26}, {6, 30}, {6, 34},
        {6, 22, 38}, {6, 24, 42}, {6, 26, 46}, {6, 28, 50}, {6, 30, 54}, {6, 32, 58}
    };

    // Per-version specs: {totalCodewords, ecPerBlockL, numBlocksL, ecPerBlockM, numBlocksM}
    // Exact ISO/IEC 18004 Table 9 values for versions 1..12.
    static final int[][] VER_SPEC = {
        {26,   7, 1, 10, 1},   // v1  (21x21)
        {44,  10, 1, 16, 1},   // v2  (25x25)
        {70,  15, 1, 26, 1},   // v3  (29x29)
        {100, 20, 1, 18, 2},   // v4  (33x33)
        {134, 26, 1, 24, 2},   // v5  (37x37)
        {172, 18, 2, 16, 4},   // v6  (41x41)
        {196, 20, 2, 18, 4},   // v7  (45x45)
        {242, 24, 2, 22, 4},   // v8  (49x49)
        {292, 30, 2, 22, 5},   // v9  (53x53)
        {346, 18, 4, 26, 5},   // v10 (57x57)
        {404, 20, 4, 30, 5},   // v11 (61x61)
        {466, 24, 4, 22, 8}    // v12 (65x65)
    };

    private FlxQrEncoder() { }

    /** Encodes UTF-8 text into a standard QR boolean matrix (`true` = dark module). */
    public static boolean[][] encodeMatrix(String text) {
        if (text == null) text = "";
        byte[] payload = text.getBytes(StandardCharsets.UTF_8);
        int ecLevel = EC_M;
        int version = chooseVersion(payload.length, ecLevel);
        if (version < 0) {
            ecLevel = EC_L;
            version = chooseVersion(payload.length, ecLevel);
        }
        if (version < 0) {
            throw new IllegalArgumentException("QR payload too long: " + payload.length + " bytes");
        }
        return encodeMatrix(payload, version, ecLevel);
    }

    /** Renders a crisp scannable QR Bitmap with 4-module quiet zone. */
    public static Bitmap renderBitmap(String text, int sizePx, int fgColor, int bgColor) {
        boolean[][] matrix = encodeMatrix(text);
        int modules = matrix.length;
        int quiet = 4;
        int total = modules + quiet * 2;
        int scale = Math.max(1, sizePx / total);
        int actual = total * scale;
        int[] pixels = new int[actual * actual];
        Arrays.fill(pixels, bgColor);
        for (int y = 0; y < modules; y++) {
            for (int x = 0; x < modules; x++) {
                if (!matrix[y][x]) continue;
                int py0 = (y + quiet) * scale;
                int px0 = (x + quiet) * scale;
                for (int dy = 0; dy < scale; dy++) {
                    int rowOff = (py0 + dy) * actual + px0;
                    for (int dx = 0; dx < scale; dx++) pixels[rowOff + dx] = fgColor;
                }
            }
        }
        Bitmap bmp = Bitmap.createBitmap(actual, actual, Bitmap.Config.ARGB_8888);
        bmp.setPixels(pixels, 0, actual, 0, 0, actual, actual);
        return bmp;
    }

    private static int chooseVersion(int byteLen, int ecLevel) {
        for (int v = 1; v <= VER_SPEC.length; v++) {
            int dataCap = dataCodewordsFor(v, ecLevel);
            int ccBits = v <= 9 ? 8 : 16;
            int reqBits = 4 + ccBits + byteLen * 8;
            if ((reqBits + 7) / 8 <= dataCap) return v;
        }
        return -1;
    }

    static int dataCodewordsFor(int version, int ecLevel) {
        int[] sp = VER_SPEC[version - 1];
        int ecPer = ecLevel == EC_M ? sp[3] : sp[1];
        int blocks = ecLevel == EC_M ? sp[4] : sp[2];
        return sp[0] - ecPer * blocks;
    }

    private static boolean[][] encodeMatrix(byte[] payload, int version, int ecLevel) {
        int[] sp = VER_SPEC[version - 1];
        int totalCw = sp[0];
        int ecPerBlock = ecLevel == EC_M ? sp[3] : sp[1];
        int numBlocks = ecLevel == EC_M ? sp[4] : sp[2];
        int dataCw = totalCw - ecPerBlock * numBlocks;

        byte[] dataBytes = buildByteModeData(payload, version, dataCw);
        byte[] finalCodewords = interleaveWithEcc(dataBytes, numBlocks, ecPerBlock);

        int size = 17 + 4 * version;
        boolean[][] isFunc = new boolean[size][size];
        boolean[][] base = new boolean[size][size];
        drawFunctionPatterns(base, isFunc, version);
        placeCodewords(base, isFunc, finalCodewords);

        int bestMask = 0;
        int bestPenalty = Integer.MAX_VALUE;
        boolean[][] best = null;
        for (int mask = 0; mask < 8; mask++) {
            boolean[][] cand = applyMask(base, isFunc, mask);
            drawFormatBits(cand, ecLevel, mask);
            if (version >= 7) drawVersionBits(cand, version);
            int pen = computePenalty(cand);
            if (pen < bestPenalty) {
                bestPenalty = pen;
                bestMask = mask;
                best = cand;
            }
        }
        if (best == null) {
            best = applyMask(base, isFunc, bestMask);
            drawFormatBits(best, ecLevel, bestMask);
        }
        return best;
    }

    private static byte[] buildByteModeData(byte[] payload, int version, int dataCw) {
        int totalBits = dataCw * 8;
        byte[] bits = new byte[totalBits];
        int pos = 0;
        pos = appendBits(bits, pos, 0x4, 4); // Byte mode indicator
        pos = appendBits(bits, pos, payload.length, version <= 9 ? 8 : 16);
        for (byte b : payload) pos = appendBits(bits, pos, b & 0xFF, 8);
        int term = Math.min(4, totalBits - pos);
        pos += term;
        while ((pos & 7) != 0) pos++;

        byte[] out = new byte[dataCw];
        int bytePos = pos / 8;
        for (int i = 0; i < bytePos; i++) {
            int val = 0;
            for (int b = 0; b < 8; b++) val = (val << 1) | bits[i * 8 + b];
            out[i] = (byte) val;
        }
        int padIdx = 0;
        for (int i = bytePos; i < dataCw; i++) {
            out[i] = (byte) ((padIdx++ & 1) == 0 ? 0xEC : 0x11);
        }
        return out;
    }

    private static int appendBits(byte[] bits, int pos, int val, int count) {
        for (int i = count - 1; i >= 0; i--) {
            bits[pos++] = (byte) ((val >>> i) & 1);
        }
        return pos;
    }

    private static byte[] interleaveWithEcc(byte[] data, int numBlocks, int ecPerBlock) {
        int shortDataLen = data.length / numBlocks;
        int numLong = data.length % numBlocks;
        int numShort = numBlocks - numLong;

        byte[][] dataBlocks = new byte[numBlocks][];
        byte[][] ecBlocks = new byte[numBlocks][];
        int offset = 0;
        for (int b = 0; b < numBlocks; b++) {
            int len = shortDataLen + (b >= numShort ? 1 : 0);
            dataBlocks[b] = Arrays.copyOfRange(data, offset, offset + len);
            ecBlocks[b] = FlxQrGf256.rsEncode(dataBlocks[b], ecPerBlock);
            offset += len;
        }

        byte[] result = new byte[data.length + numBlocks * ecPerBlock];
        int outPos = 0;
        int maxDataLen = shortDataLen + (numLong > 0 ? 1 : 0);
        for (int i = 0; i < maxDataLen; i++) {
            for (int b = 0; b < numBlocks; b++) {
                if (i < dataBlocks[b].length) result[outPos++] = dataBlocks[b][i];
            }
        }
        for (int i = 0; i < ecPerBlock; i++) {
            for (int b = 0; b < numBlocks; b++) result[outPos++] = ecBlocks[b][i];
        }
        return result;
    }

    private static void drawFunctionPatterns(boolean[][] m, boolean[][] f, int version) {
        int sz = m.length;
        // Timing patterns
        for (int i = 0; i < sz; i++) {
            setFunc(m, f, i, 6, (i & 1) == 0);
            setFunc(m, f, 6, i, (i & 1) == 0);
        }
        // Finder patterns + separators
        drawFinder(m, f, 3, 3);
        drawFinder(m, f, sz - 4, 3);
        drawFinder(m, f, 3, sz - 4);
        // Alignment patterns
        int[] ap = ALIGN_POS[version - 1];
        for (int ay : ap) {
            for (int ax : ap) {
                if ((ax <= 8 && ay <= 8) || (ax >= sz - 9 && ay <= 8) || (ax <= 8 && ay >= sz - 9)) continue;
                drawAlignment(m, f, ax, ay);
            }
        }
        // Format info reservation + dark module
        for (int i = 0; i < 9; i++) {
            if (i != 6) {
                f[8][i] = true;
                f[i][8] = true;
            }
        }
        for (int i = sz - 8; i < sz; i++) {
            f[8][i] = true;
            f[i][8] = true;
        }
        setFunc(m, f, 8, sz - 8, true);
        // Version info reservation for v7+
        if (version >= 7) {
            for (int i = 0; i < 6; i++) {
                for (int j = 0; j < 3; j++) {
                    f[i][sz - 11 + j] = true;
                    f[sz - 11 + j][i] = true;
                }
            }
        }
    }

    private static void setFunc(boolean[][] m, boolean[][] f, int x, int y, boolean dark) {
        if (x >= 0 && y >= 0 && x < m.length && y < m.length) {
            m[y][x] = dark;
            f[y][x] = true;
        }
    }

    private static void drawFinder(boolean[][] m, boolean[][] f, int cx, int cy) {
        for (int dy = -4; dy <= 4; dy++) {
            for (int dx = -4; dx <= 4; dx++) {
                int dist = Math.max(Math.abs(dx), Math.abs(dy));
                boolean dark = dist != 2 && dist != 4;
                setFunc(m, f, cx + dx, cy + dy, dark);
            }
        }
    }

    private static void drawAlignment(boolean[][] m, boolean[][] f, int cx, int cy) {
        for (int dy = -2; dy <= 2; dy++) {
            for (int dx = -2; dx <= 2; dx++) {
                int dist = Math.max(Math.abs(dx), Math.abs(dy));
                setFunc(m, f, cx + dx, cy + dy, dist != 1);
            }
        }
    }

    private static void placeCodewords(boolean[][] m, boolean[][] f, byte[] codewords) {
        int sz = m.length;
        int bitIdx = 0;
        int totalBits = codewords.length * 8;
        for (int right = sz - 1; right >= 1; right -= 2) {
            if (right == 6) right = 5;
            boolean upward = (((sz - 1 - right) / 2) & 1) == 0;
            for (int step = 0; step < sz; step++) {
                int y = upward ? (sz - 1 - step) : step;
                for (int j = 0; j < 2; j++) {
                    int x = right - j;
                    if (!f[y][x]) {
                        boolean dark = false;
                        if (bitIdx < totalBits) {
                            dark = (((codewords[bitIdx >>> 3] & 0xFF) >>> (7 - (bitIdx & 7))) & 1) != 0;
                            bitIdx++;
                        }
                        m[y][x] = dark;
                    }
                }
            }
        }
    }

    static boolean maskBit(int mask, int x, int y) {
        switch (mask) {
            case 0: return ((x + y) & 1) == 0;
            case 1: return (y & 1) == 0;
            case 2: return (x % 3) == 0;
            case 3: return ((x + y) % 3) == 0;
            case 4: return (((y / 2) + (x / 3)) & 1) == 0;
            case 5: return ((x * y) % 2 + (x * y) % 3) == 0;
            case 6: return ((((x * y) % 2) + ((x * y) % 3)) & 1) == 0;
            default: return ((((x + y) % 2) + ((x * y) % 3)) & 1) == 0;
        }
    }

    private static boolean[][] applyMask(boolean[][] base, boolean[][] f, int mask) {
        int sz = base.length;
        boolean[][] out = new boolean[sz][sz];
        for (int y = 0; y < sz; y++) {
            for (int x = 0; x < sz; x++) {
                out[y][x] = f[y][x] ? base[y][x] : (base[y][x] ^ maskBit(mask, x, y));
            }
        }
        return out;
    }

    private static void drawFormatBits(boolean[][] m, int ecLevel, int mask) {
        int ecBits = ecLevel == EC_M ? 0 : 1; // M=00, L=01
        int data = (ecBits << 3) | mask;
        int rem = data;
        for (int i = 0; i < 10; i++) rem = (rem << 1) ^ (((rem >>> 9) & 1) * 0x537);
        int bits = ((data << 10) | rem) ^ 0x5412;
        int sz = m.length;
        for (int i = 0; i <= 5; i++) m[8][i] = ((bits >>> (14 - i)) & 1) != 0;
        m[8][7] = ((bits >>> 8) & 1) != 0;
        m[8][8] = ((bits >>> 7) & 1) != 0;
        m[7][8] = ((bits >>> 6) & 1) != 0;
        for (int i = 9; i < 15; i++) m[14 - i][8] = ((bits >>> (14 - i)) & 1) != 0;
        for (int i = 0; i < 8; i++) m[8][sz - 1 - i] = ((bits >>> i) & 1) != 0;
        for (int i = 8; i < 15; i++) m[sz - 15 + i][8] = ((bits >>> i) & 1) != 0;
        m[sz - 8][8] = true;
    }

    private static void drawVersionBits(boolean[][] m, int version) {
        int rem = version;
        for (int i = 0; i < 12; i++) rem = (rem << 1) ^ (((rem >>> 11) & 1) * 0x1F25);
        int bits = (version << 12) | rem;
        int sz = m.length;
        for (int i = 0; i < 18; i++) {
            boolean dark = ((bits >>> i) & 1) != 0;
            int a = sz - 11 + (i % 3);
            int b = i / 3;
            m[b][a] = dark;
            m[a][b] = dark;
        }
    }

    private static int computePenalty(boolean[][] m) {
        int sz = m.length;
        int pen = 0;
        for (int y = 0; y < sz; y++) {
            int run = 1;
            for (int x = 1; x < sz; x++) {
                if (m[y][x] == m[y][x - 1]) {
                    run++;
                    if (run == 5) pen += 3; else if (run > 5) pen++;
                } else run = 1;
            }
        }
        for (int x = 0; x < sz; x++) {
            int run = 1;
            for (int y = 1; y < sz; y++) {
                if (m[y][x] == m[y - 1][x]) {
                    run++;
                    if (run == 5) pen += 3; else if (run > 5) pen++;
                } else run = 1;
            }
        }
        for (int y = 0; y < sz - 1; y++) {
            for (int x = 0; x < sz - 1; x++) {
                boolean c = m[y][x];
                if (c == m[y][x + 1] && c == m[y + 1][x] && c == m[y + 1][x + 1]) pen += 3;
            }
        }
        int dark = 0;
        for (boolean[] row : m) for (boolean v : row) if (v) dark++;
        int k = Math.abs(dark * 20 - sz * sz * 10) / (sz * sz);
        return pen + k * 10;
    }
}
