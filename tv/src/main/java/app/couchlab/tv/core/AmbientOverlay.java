package app.couchlab.tv.core;

/**
 * Clock and brightness limiting drawn on top of an ambient scene.
 *
 * Burn-in protection: the clock moves to a new position every five minutes,
 * within a small box, so no pixel shows the same digit edge for hours on
 * OLED panels.
 */
public final class AmbientOverlay {
    private AmbientOverlay() {}

    /** Title-safe inset on each side (5% of width, 7% of height) plus room for drift. */
    static final float SAFE_X = 0.07f;
    static final float SAFE_TOP = 0.09f;
    /** Baseline of the date line for clocks at the bottom. */
    static final float DATE_BASELINE = 0.906f;

    /** Offset of the clock as a fraction of width/height, stable for 5-minute slots. */
    public static float[] drift(long epochMillis) {
        long slot = epochMillis / (5 * 60_000L);
        float fx = (float) (Noise.value(slot * 0.73, 401) - 0.5) * 0.06f;
        float fy = (float) (Noise.value(slot * 0.91, 402) - 0.5) * 0.05f;
        return new float[] {fx, fy};
    }

    /**
     * Where the clock's time baseline goes, and its alignment.
     *
     * @return {x, baseline, align}
     */
    static float[] clockAnchor(AmbientSettings s, float w, float h, long epochMillis) {
        float[] d = drift(epochMillis);
        float big = h * s.clockSize.height;
        float small = h * 0.028f;
        float bottomTime = h * DATE_BASELINE - small * 1.65f;
        float topTime = h * SAFE_TOP + big * 0.8f;
        switch (s.clockPosition) {
            case BOTTOM_RIGHT:
                return new float[] {w * (1 - SAFE_X + d[0]), bottomTime + h * d[1], Painter.ALIGN_RIGHT};
            case TOP_RIGHT:
                return new float[] {w * (1 - SAFE_X + d[0]), topTime + h * Math.abs(d[1]), Painter.ALIGN_RIGHT};
            case CENTER:
                return new float[] {w * (0.5f + d[0]), h * (0.5f + d[1]) + big * 0.35f, Painter.ALIGN_CENTER};
            case BOTTOM_LEFT:
            default:
                return new float[] {w * (SAFE_X + d[0]), bottomTime + h * d[1], Painter.ALIGN_LEFT};
        }
    }

    public static void draw(Painter p, float w, float h, long epochMillis, String time, String date,
            AmbientSettings s) {
        if (s.clock && time != null) {
            float[] a = clockAnchor(s, w, h, epochMillis);
            float x = a[0];
            float y = a[1];
            int align = (int) a[2];
            float big = h * s.clockSize.height;
            float small = h * 0.028f;
            if (s.clockScrim) {
                // A soft dark patch, not a box: readable over bright images without a hard edge.
                float tw = Math.max(p.textWidth(time, big, true), date == null ? 0 : p.textWidth(date, small, false));
                float cx = align == Painter.ALIGN_LEFT ? x + tw / 2 : align == Painter.ALIGN_RIGHT ? x - tw / 2 : x;
                float cy = y - big * 0.3f;
                p.radial(cx, cy, Math.max(tw * 0.75f, big * 1.6f), 0x8C000000, 0x00000000);
            }
            // A faint shadow keeps the clock readable over bright user images.
            p.text(time, x + h * 0.002f, y + h * 0.003f, big, 0x66000000, true, align);
            p.text(time, x, y, big, Colors.withAlpha(Colors.INK, 0.92f), true, align);
            if (date != null) {
                p.text(date, x + h * 0.002f, y + small * 1.65f, small, Colors.withAlpha(Colors.INK_MUTED, 0.95f), false,
                        align);
            }
        }
        dim(p, w, h, s.brightness);
    }

    /** Darken the whole picture to the configured maximum brightness. */
    public static void dim(Painter p, float w, float h, float brightness) {
        float b = Math.max(0.4f, Math.min(1f, brightness));
        if (b < 1f) {
            p.rect(0, 0, w, h, Colors.withAlpha(0xFF000000, 1f - b));
        }
    }
}
