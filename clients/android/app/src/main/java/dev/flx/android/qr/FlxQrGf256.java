// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.qr;

import java.util.Arrays;

/**
 * Pure-Java Apache-2.0 GF(256) arithmetic (primitive polynomial 0x11D) and
 * Reed-Solomon encoder + Berlekamp-Massey/Forney decoder for ISO/IEC 18004 QR codes.
 */
public final class FlxQrGf256 {
    private static final int PRIMITIVE = 0x11D;
    private static final int[] EXP = new int[512];
    private static final int[] LOG = new int[256];

    static {
        int x = 1;
        for (int i = 0; i < 255; i++) {
            EXP[i] = x;
            LOG[x] = i;
            x <<= 1;
            if ((x & 0x100) != 0) x ^= PRIMITIVE;
        }
        for (int i = 255; i < 512; i++) {
            EXP[i] = EXP[i - 255];
        }
    }

    private FlxQrGf256() { }

    public static int add(int a, int b) { return a ^ b; }

    public static int mul(int a, int b) {
        if (a == 0 || b == 0) return 0;
        return EXP[LOG[a] + LOG[b]];
    }

    public static int inv(int a) {
        if (a == 0) throw new ArithmeticException("GF(256) inverse of 0");
        return EXP[255 - LOG[a]];
    }

    public static int exp(int i) { return EXP[((i % 255) + 255) % 255]; }

    /** Computes `ecCount` Reed-Solomon parity bytes for `data` (standard QR generator x - alpha^0 .. alpha^(ecCount-1)). */
    public static byte[] rsEncode(byte[] data, int ecCount) {
        int[] gen = generatorPoly(ecCount);
        int[] rem = new int[ecCount];
        for (byte b : data) {
            int factor = (b & 0xFF) ^ rem[0];
            System.arraycopy(rem, 1, rem, 0, ecCount - 1);
            rem[ecCount - 1] = 0;
            if (factor != 0) {
                for (int j = 0; j < ecCount; j++) {
                    rem[j] ^= mul(gen[j + 1], factor);
                }
            }
        }
        byte[] out = new byte[ecCount];
        for (int i = 0; i < ecCount; i++) out[i] = (byte) rem[i];
        return out;
    }

    private static int[] generatorPoly(int degree) {
        int[] poly = new int[]{1};
        for (int i = 0; i < degree; i++) {
            int root = EXP[i];
            int[] next = new int[poly.length + 1];
            for (int j = 0; j < poly.length; j++) {
                next[j] ^= poly[j];
                next[j + 1] ^= mul(poly[j], root);
            }
            poly = next;
        }
        return poly;
    }

    /**
     * In-place Reed-Solomon error correction on `codewords` (length = dataLen + ecCount).
     * Returns true if valid or successfully corrected, false if uncorrectable.
     */
    public static boolean rsDecode(int[] codewords, int ecCount) {
        int n = codewords.length;
        int[] syndromes = new int[ecCount];
        boolean hasError = false;
        for (int i = 0; i < ecCount; i++) {
            int eval = evalPoly(codewords, EXP[i]);
            syndromes[i] = eval;
            if (eval != 0) hasError = true;
        }
        if (!hasError) return true;

        // Euclidean algorithm on x^ecCount and S(x)
        int[] rLast = new int[ecCount + 1];
        rLast[0] = 1; // x^ecCount in descending degree order
        int[] r = new int[ecCount];
        for (int i = 0; i < ecCount; i++) r[ecCount - 1 - i] = syndromes[i];
        r = trimLeadingZeros(r);

        int[] tLast = new int[]{0};
        int[] t = new int[]{1};
        int half = ecCount / 2;

        while (degree(r) >= half) {
            int[] rLastLast = rLast;
            int[] tLastLast = tLast;
            rLast = r;
            tLast = t;
            if (isZero(rLast)) return false;

            r = rLastLast;
            int[] q = new int[]{0};
            int dltInv = inv(rLast[0]);
            while (degree(r) >= degree(rLast) && !isZero(r)) {
                int degDiff = degree(r) - degree(rLast);
                int scale = mul(r[0], dltInv);
                q = polyAdd(q, monomial(degDiff, scale));
                r = polyAdd(r, polyMulMonomial(rLast, degDiff, scale));
            }
            t = polyAdd(polyMul(q, tLast), tLastLast);
            if (degree(r) >= degree(rLast)) return false;
        }

        int sigmaTildeAtZero = t[t.length - 1];
        if (sigmaTildeAtZero == 0) return false;
        int inverse = inv(sigmaTildeAtZero);
        int[] sigma = polyScale(t, inverse);
        int[] omega = polyScale(r, inverse);

        int numErrors = degree(sigma);
        if (numErrors <= 0 || numErrors > half) return false;

        // Chien search: find error locators X_i where sigma(X_i^-1) == 0
        int[] errorLocations = new int[numErrors];
        int found = 0;
        for (int i = 1; i < 256 && found < numErrors; i++) {
            if (evalPoly(sigma, i) == 0) {
                errorLocations[found++] = inv(i);
            }
        }
        if (found != numErrors) return false;

        // Forney algorithm: compute error magnitudes
        for (int i = 0; i < numErrors; i++) {
            int xiInverse = inv(errorLocations[i]);
            int denom = 1;
            for (int j = 0; j < numErrors; j++) {
                if (i != j) {
                    int term = mul(errorLocations[j], xiInverse);
                    denom = mul(denom, term ^ 1);
                }
            }
            if (denom == 0) return false;
            int mag = mul(evalPoly(omega, xiInverse), inv(denom));
            int pos = n - 1 - LOG[errorLocations[i]];
            if (pos < 0 || pos >= n) return false;
            codewords[pos] ^= mag;
        }

        // Verify all syndromes are now 0
        for (int i = 0; i < ecCount; i++) {
            if (evalPoly(codewords, EXP[i]) != 0) return false;
        }
        return true;
    }

    private static int evalPoly(int[] p, int x) {
        int res = 0;
        for (int c : p) res = mul(res, x) ^ c;
        return res;
    }

    private static int degree(int[] p) { return p.length - 1; }
    private static boolean isZero(int[] p) { return p.length == 1 && p[0] == 0; }

    private static int[] trimLeadingZeros(int[] p) {
        int idx = 0;
        while (idx < p.length - 1 && p[idx] == 0) idx++;
        return idx == 0 ? p : Arrays.copyOfRange(p, idx, p.length);
    }

    private static int[] monomial(int deg, int coeff) {
        if (coeff == 0) return new int[]{0};
        int[] out = new int[deg + 1];
        out[0] = coeff;
        return out;
    }

    private static int[] polyAdd(int[] a, int[] b) {
        int len = Math.max(a.length, b.length);
        int[] out = new int[len];
        int da = len - a.length;
        int db = len - b.length;
        for (int i = 0; i < len; i++) {
            int va = i >= da ? a[i - da] : 0;
            int vb = i >= db ? b[i - db] : 0;
            out[i] = va ^ vb;
        }
        return trimLeadingZeros(out);
    }

    private static int[] polyMulMonomial(int[] a, int deg, int coeff) {
        if (coeff == 0 || isZero(a)) return new int[]{0};
        int[] out = new int[a.length + deg];
        for (int i = 0; i < a.length; i++) out[i] = mul(a[i], coeff);
        return trimLeadingZeros(out);
    }

    private static int[] polyMul(int[] a, int[] b) {
        if (isZero(a) || isZero(b)) return new int[]{0};
        int[] out = new int[a.length + b.length - 1];
        for (int i = 0; i < a.length; i++) {
            for (int j = 0; j < b.length; j++) {
                out[i + j] ^= mul(a[i], b[j]);
            }
        }
        return trimLeadingZeros(out);
    }

    private static int[] polyScale(int[] a, int s) {
        if (s == 0 || isZero(a)) return new int[]{0};
        int[] out = new int[a.length];
        for (int i = 0; i < a.length; i++) out[i] = mul(a[i], s);
        return trimLeadingZeros(out);
    }
}
