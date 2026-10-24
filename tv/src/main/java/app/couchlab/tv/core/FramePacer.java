package app.couchlab.tv.core;

/**
 * Decides on which display refreshes (vsync) the ambient scene draws, so a
 * 33 ms interval means every second refresh at 60 Hz rather than "33 ms
 * after the last frame finished plus the wait for the next refresh". Frames
 * land on whole refreshes, evenly spaced: 33 ms at 50 Hz becomes a steady
 * 40 ms rather than alternating 20 and 40 ms.
 */
public final class FramePacer {
    /** Refreshes arriving this early still count, so 33 ms at 60 Hz is every 2nd and not every 3rd. */
    static final long SLACK_NANOS = 4_000_000L;

    private long last = -1;

    /** @param vsyncNanos frame time from {@code Choreographer} */
    public boolean due(long vsyncNanos, int intervalMs) {
        if (last < 0 || vsyncNanos - last >= intervalMs * 1_000_000L - SLACK_NANOS) {
            last = vsyncNanos;
            return true;
        }
        return false;
    }

    public void reset() {
        last = -1;
    }
}
