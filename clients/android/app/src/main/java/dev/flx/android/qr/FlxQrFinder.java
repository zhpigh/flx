// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.qr;

import java.util.ArrayList;
import java.util.List;

/**
 * Pure-Java Apache-2.0 QR code finder pattern detector, adaptive local binarizer,
 * and projective grid sampler (works on live camera YUV Y-planes and gallery bitmaps).
 */
final class FlxQrFinder {
    static final class FinderCenter {
        float x;
        float y;
        float moduleSize;
        int count;

        FinderCenter(float x, float y, float moduleSize) {
            this.x = x;
            this.y = y;
            this.moduleSize = moduleSize;
            this.count = 1;
        }
    }

    private FlxQrFinder() { }

    /** Adaptive local-mean binarization using 2D integral image (handles uneven camera lighting). */
    static boolean[] binarizeAdaptive(byte[] luma, int width, int height) {
        long[] integral = new long[(width + 1) * (height + 1)];
        int stride = width + 1;
        for (int y = 0; y < height; y++) {
            long rowSum = 0;
            int srcOff = y * width;
            int dstOff = (y + 1) * stride;
            int prevOff = y * stride;
            for (int x = 0; x < width; x++) {
                rowSum += luma[srcOff + x] & 0xFF;
                integral[dstOff + x + 1] = integral[prevOff + x + 1] + rowSum;
            }
        }
        int radius = Math.max(8, Math.min(width, height) / 16);
        boolean[] bits = new boolean[width * height];
        for (int y = 0; y < height; y++) {
            int y0 = Math.max(0, y - radius);
            int y1 = Math.min(height, y + radius + 1);
            int rowOff = y * width;
            int i0 = y0 * stride;
            int i1 = y1 * stride;
            for (int x = 0; x < width; x++) {
                int x0 = Math.max(0, x - radius);
                int x1 = Math.min(width, x + radius + 1);
                long sum = integral[i1 + x1] - integral[i0 + x1] - integral[i1 + x0] + integral[i0 + x0];
                int area = (x1 - x0) * (y1 - y0);
                int lum = luma[rowOff + x] & 0xFF;
                // Dark pixel if noticeably darker than local neighborhood mean
                bits[rowOff + x] = (long) lum * area * 100L < sum * 88L;
            }
        }
        return bits;
    }

    /** Fast global-Otsu-like midpoint binarizer for crisp screen/generated QR bitmaps. */
    static boolean[] binarizeGlobal(byte[] luma, int width, int height) {
        int min = 255, max = 0;
        for (byte b : luma) {
            int v = b & 0xFF;
            if (v < min) min = v;
            if (v > max) max = v;
        }
        int thresh = (min + max) / 2;
        boolean[] bits = new boolean[width * height];
        for (int i = 0; i < luma.length; i++) bits[i] = (luma[i] & 0xFF) < thresh;
        return bits;
    }

    /** Locates QR finder centers and samples candidate NxN module grids. */
    static List<boolean[][]> detectAndSample(boolean[] bits, int w, int h) {
        List<boolean[][]> candidates = new ArrayList<>();
        List<FinderCenter> centers = findPatterns(bits, w, h);
        if (centers.size() < 3) return candidates;

        // Sort strongest clusters first (top 6)
        centers.sort((a, b) -> Integer.compare(b.count, a.count));
        int limit = Math.min(centers.size(), 6);
        for (int i = 0; i < limit; i++) {
            for (int j = i + 1; j < limit; j++) {
                for (int k = j + 1; k < limit; k++) {
                    FinderCenter[] ordered = orderThreeFinders(centers.get(i), centers.get(j), centers.get(k));
                    if (ordered == null) continue;
                    boolean[][] grid = sampleGridFromFinders(bits, w, h, ordered[0], ordered[1], ordered[2]);
                    if (grid != null) candidates.add(grid);
                    if (candidates.size() >= 6) return candidates;
                }
            }
        }
        return candidates;
    }

    private static List<FinderCenter> findPatterns(boolean[] bits, int w, int h) {
        List<FinderCenter> found = new ArrayList<>();
        int rowStep = Math.max(1, h / 160);
        int[] state = new int[5];
        for (int y = rowStep / 2; y < h; y += rowStep) {
            int curState = 0;
            state[0] = state[1] = state[2] = state[3] = state[4] = 0;
            int rowOff = y * w;
            for (int x = 0; x < w; x++) {
                if (bits[rowOff + x]) {
                    if ((curState & 1) == 1) curState++;
                    state[curState]++;
                } else {
                    if ((curState & 1) == 0) {
                        if (curState == 4) {
                            if (isFinderRatio(state)) handleCandidate(bits, w, h, state, y, x, found);
                            state[0] = state[2];
                            state[1] = state[3];
                            state[2] = state[4];
                            state[3] = 1;
                            state[4] = 0;
                            curState = 3;
                        } else {
                            curState++;
                            state[curState]++;
                        }
                    } else {
                        state[curState]++;
                    }
                }
            }
            if (curState == 4 && isFinderRatio(state)) {
                handleCandidate(bits, w, h, state, y, w, found);
            }
        }
        return found;
    }

    private static boolean isFinderRatio(int[] s) {
        int total = s[0] + s[1] + s[2] + s[3] + s[4];
        if (total < 7) return false;
        float mod = total / 7.0f;
        float maxVar = mod * 0.55f;
        return Math.abs(mod - s[0]) < maxVar
            && Math.abs(mod - s[1]) < maxVar
            && Math.abs(3.0f * mod - s[2]) < 3.0f * maxVar
            && Math.abs(mod - s[3]) < maxVar
            && Math.abs(mod - s[4]) < maxVar;
    }

    private static void handleCandidate(
        boolean[] bits, int w, int h, int[] s, int y, int endX, List<FinderCenter> out
    ) {
        int total = s[0] + s[1] + s[2] + s[3] + s[4];
        float cx = (endX - s[4] - s[3]) - s[2] * 0.5f;
        int ix = Math.round(cx);
        if (ix < 0 || ix >= w) return;
        float cy = crossCheckVertical(bits, w, h, y, ix, s[2], total);
        if (Float.isNaN(cy)) return;
        int iy = Math.round(cy);
        if (iy < 0 || iy >= h) return;
        float cx2 = crossCheckHorizontal(bits, w, h, ix, iy, s[2], total);
        if (Float.isNaN(cx2)) return;
        float mod = total / 7.0f;
        for (FinderCenter fc : out) {
            if (Math.abs(fc.x - cx2) <= mod * 1.5f && Math.abs(fc.y - cy) <= mod * 1.5f) {
                int c = fc.count + 1;
                fc.x = (fc.x * fc.count + cx2) / c;
                fc.y = (fc.y * fc.count + cy) / c;
                fc.moduleSize = (fc.moduleSize * fc.count + mod) / c;
                fc.count = c;
                return;
            }
        }
        out.add(new FinderCenter(cx2, cy, mod));
    }

    private static float crossCheckVertical(boolean[] bits, int w, int h, int startY, int cx, int maxCount, int origTotal) {
        int[] s = new int[5];
        int y = startY;
        while (y >= 0 && bits[y * w + cx]) { s[2]++; y--; }
        if (y < 0) return Float.NaN;
        while (y >= 0 && !bits[y * w + cx] && s[1] <= maxCount) { s[1]++; y--; }
        if (y < 0 || s[1] > maxCount) return Float.NaN;
        while (y >= 0 && bits[y * w + cx] && s[0] <= maxCount) { s[0]++; y--; }
        if (s[0] > maxCount) return Float.NaN;

        y = startY + 1;
        while (y < h && bits[y * w + cx]) { s[2]++; y++; }
        if (y == h) return Float.NaN;
        while (y < h && !bits[y * w + cx] && s[3] < maxCount) { s[3]++; y++; }
        if (y == h || s[3] >= maxCount) return Float.NaN;
        while (y < h && bits[y * w + cx] && s[4] < maxCount) { s[4]++; y++; }
        if (s[4] >= maxCount) return Float.NaN;

        int total = s[0] + s[1] + s[2] + s[3] + s[4];
        if (5 * Math.abs(total - origTotal) >= 2 * origTotal) return Float.NaN;
        return isFinderRatio(s) ? ((y - s[4] - s[3]) - s[2] * 0.5f) : Float.NaN;
    }

    private static float crossCheckHorizontal(boolean[] bits, int w, int h, int startX, int cy, int maxCount, int origTotal) {
        int[] s = new int[5];
        int row = cy * w;
        int x = startX;
        while (x >= 0 && bits[row + x]) { s[2]++; x--; }
        if (x < 0) return Float.NaN;
        while (x >= 0 && !bits[row + x] && s[1] <= maxCount) { s[1]++; x--; }
        if (x < 0 || s[1] > maxCount) return Float.NaN;
        while (x >= 0 && bits[row + x] && s[0] <= maxCount) { s[0]++; x--; }
        if (s[0] > maxCount) return Float.NaN;

        x = startX + 1;
        while (x < w && bits[row + x]) { s[2]++; x++; }
        if (x == w) return Float.NaN;
        while (x < w && !bits[row + x] && s[3] < maxCount) { s[3]++; x++; }
        if (x == w || s[3] >= maxCount) return Float.NaN;
        while (x < w && bits[row + x] && s[4] < maxCount) { s[4]++; x++; }
        if (s[4] >= maxCount) return Float.NaN;

        int total = s[0] + s[1] + s[2] + s[3] + s[4];
        if (5 * Math.abs(total - origTotal) >= 2 * origTotal) return Float.NaN;
        return isFinderRatio(s) ? ((x - s[4] - s[3]) - s[2] * 0.5f) : Float.NaN;
    }

    /** Orders 3 finder centers into {topLeft, topRight, bottomLeft}. */
    private static FinderCenter[] orderThreeFinders(FinderCenter a, FinderCenter b, FinderCenter c) {
        float dab = dist(a, b);
        float dbc = dist(b, c);
        float dac = dist(a, c);
        FinderCenter tl, p1, p2;
        if (dbc >= dab && dbc >= dac) { tl = a; p1 = b; p2 = c; }
        else if (dac >= dab && dac >= dbc) { tl = b; p1 = a; p2 = c; }
        else { tl = c; p1 = a; p2 = b; }

        float d1 = dist(tl, p1);
        float d2 = dist(tl, p2);
        if (d1 < 10f || d2 < 10f) return null;
        float ratio = d1 > d2 ? d1 / d2 : d2 / d1;
        if (ratio > 1.35f) return null;
        // Cross product (p1 - tl) x (p2 - tl): in screen coords (y down), TR x BL > 0
        float cross = (p1.x - tl.x) * (p2.y - tl.y) - (p1.y - tl.y) * (p2.x - tl.x);
        FinderCenter tr = cross > 0 ? p1 : p2;
        FinderCenter bl = cross > 0 ? p2 : p1;
        return new FinderCenter[]{tl, tr, bl};
    }

    private static boolean[][] sampleGridFromFinders(
        boolean[] bits, int w, int h, FinderCenter tl, FinderCenter tr, FinderCenter bl
    ) {
        float avgMod = (tl.moduleSize + tr.moduleSize + bl.moduleSize) / 3.0f;
        if (avgMod < 1.0f) return null;
        float distX = dist(tl, tr);
        float distY = dist(tl, bl);
        int dimEst = Math.round(((distX + distY) * 0.5f) / avgMod) + 7;
        // Snap dimension to valid 17 + 4*v (v = 1..12 -> dim = 21..65)
        int mod4 = (dimEst - 17) & 3;
        if (mod4 == 1) dimEst -= 1;
        else if (mod4 == 3) dimEst += 1;
        else if (mod4 == 2) dimEst += 2;
        int dim = Math.max(21, Math.min(65, dimEst));
        if ((dim - 17) % 4 != 0) return null;

        // Affine mapping from module coords (u,v) -> image (x,y) using TL(3.5,3.5), TR(dim-3.5,3.5), BL(3.5,dim-3.5)
        float span = dim - 7.0f;
        float vxX = (tr.x - tl.x) / span;
        float vxY = (tr.y - tl.y) / span;
        float vyX = (bl.x - tl.x) / span;
        float vyY = (bl.y - tl.y) / span;
        float origX = tl.x - 3.5f * vxX - 3.5f * vyX;
        float origY = tl.y - 3.5f * vxY - 3.5f * vyY;

        boolean[][] grid = new boolean[dim][dim];
        for (int row = 0; row < dim; row++) {
            float v = row + 0.5f;
            for (int col = 0; col < dim; col++) {
                float u = col + 0.5f;
                int px = Math.round(origX + u * vxX + v * vyX);
                int py = Math.round(origY + u * vxY + v * vyY);
                if (px < 0 || py < 0 || px >= w || py >= h) return null;
                grid[row][col] = bits[py * w + px];
            }
        }
        return grid;
    }

    private static float dist(FinderCenter a, FinderCenter b) {
        float dx = a.x - b.x;
        float dy = a.y - b.y;
        return (float) Math.sqrt(dx * dx + dy * dy);
    }
}
