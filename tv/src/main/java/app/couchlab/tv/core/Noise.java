package app.couchlab.tv.core;

/** Deterministic 1-D value noise with smooth interpolation, for ridgelines. */
public final class Noise {
    private Noise() {}

    private static double hash(long i, long seed) {
        long x = i * 0x9E3779B97F4A7C15L + seed * 0xBF58476D1CE4E5B9L;
        x ^= x >>> 31;
        x *= 0x94D049BB133111EBL;
        x ^= x >>> 29;
        return (x >>> 11) * 0x1.0p-53;
    }

    /** Smooth noise in [0, 1). */
    public static double value(double x, long seed) {
        long i = (long) Math.floor(x);
        double f = x - i;
        double u = f * f * (3 - 2 * f);
        return hash(i, seed) * (1 - u) + hash(i + 1, seed) * u;
    }

    /** Sum of {@code octaves} octaves, normalised to [0, 1). */
    public static double fractal(double x, long seed, int octaves) {
        double sum = 0;
        double amp = 1;
        double norm = 0;
        double freq = 1;
        for (int o = 0; o < octaves; o++) {
            sum += value(x * freq, seed + o * 7919L) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.03;
        }
        return sum / norm;
    }
}
