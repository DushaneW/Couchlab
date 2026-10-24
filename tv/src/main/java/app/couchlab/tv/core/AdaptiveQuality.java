package app.couchlab.tv.core;

import java.util.Arrays;

/**
 * Watches the time between ambient frames actually achieved and, in
 * {@link AmbientSettings.Quality#AUTO}, switches to low-power rendering when
 * the TV cannot keep up. The period between frames is used rather than the
 * time spent in {@code onDraw}: drawing calls are only recorded there and
 * executed later on the GPU, so a GPU-bound TV shows short draw times but
 * long periods (measured on the Android TV 11 emulator: about 50 ms periods
 * for a 33 ms target with 2 ms in onDraw).
 *
 * The switch is one-way for the session: flipping back and forth would
 * itself look like stutter.
 */
public final class AdaptiveQuality {
    /** Frames looked at together. */
    static final int WINDOW = 90;
    /** First frames are slower (shader compilation, bitmap uploads) and are ignored. */
    static final int WARM_UP = 30;
    /** A frame period up to this multiple of the target counts as keeping up. */
    static final float TOLERANCE = 1.4f;

    private final long[] window = new long[WINDOW];
    private int seen;
    private int filled;
    private int next;

    /**
     * Record the time since the previous frame.
     *
     * @return true exactly when this frame made {@code settings} switch to low power
     */
    public boolean record(AmbientSettings settings, long periodNanos, int frameIntervalMs) {
        if (settings.quality != AmbientSettings.Quality.AUTO || settings.degraded || frameIntervalMs <= 0) {
            return false;
        }
        seen++;
        if (seen <= WARM_UP) {
            return false;
        }
        window[next] = periodNanos;
        next = (next + 1) % WINDOW;
        filled = Math.min(WINDOW, filled + 1);
        if (filled < WINDOW) {
            return false;
        }
        long budget = (long) (frameIntervalMs * TOLERANCE * 1_000_000L);
        if (p90() > budget) {
            settings.degraded = true;
            return true;
        }
        return false;
    }

    long p90() {
        long[] copy = Arrays.copyOf(window, filled);
        Arrays.sort(copy);
        return copy[Math.min(filled - 1, (int) Math.ceil(filled * 0.9) - 1)];
    }
}
