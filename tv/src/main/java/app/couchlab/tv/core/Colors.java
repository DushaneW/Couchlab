package app.couchlab.tv.core;

/** Colour helpers and the Couchlab TV palette. */
public final class Colors {
    private Colors() {}

    public static final int NIGHT = 0xFF0F1724;
    public static final int INK = 0xFFE9F1F5;
    public static final int INK_MUTED = 0xFF9FB0BF;
    public static final int GLOW = 0xFF8CC4D4;
    /** Focus and attention: a warm lamp in a dark room. */
    public static final int LAMP = 0xFFE2A83F;

    public static int argb(int a, int r, int g, int b) {
        return (clamp255(a) << 24) | (clamp255(r) << 16) | (clamp255(g) << 8) | clamp255(b);
    }

    public static int alpha(int c) {
        return c >>> 24;
    }

    public static int withAlpha(int c, float alpha) {
        return (clamp255(Math.round(alpha * 255f)) << 24) | (c & 0xFFFFFF);
    }

    /** Linear interpolation in sRGB; adequate for the slow, low-contrast blends used here. */
    public static int lerp(int a, int b, float t) {
        t = Math.max(0f, Math.min(1f, t));
        return argb(
                Math.round(ch(a, 24) + (ch(b, 24) - ch(a, 24)) * t),
                Math.round(ch(a, 16) + (ch(b, 16) - ch(a, 16)) * t),
                Math.round(ch(a, 8) + (ch(b, 8) - ch(a, 8)) * t),
                Math.round(ch(a, 0) + (ch(b, 0) - ch(a, 0)) * t));
    }

    /** Relative luminance (WCAG) of an opaque colour. */
    public static double luminance(int c) {
        return 0.2126 * lin(ch(c, 16)) + 0.7152 * lin(ch(c, 8)) + 0.0722 * lin(ch(c, 0));
    }

    public static double contrast(int a, int b) {
        double la = luminance(a) + 0.05;
        double lb = luminance(b) + 0.05;
        return Math.max(la, lb) / Math.min(la, lb);
    }

    private static double lin(int v) {
        double s = v / 255.0;
        return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    }

    private static int ch(int c, int shift) {
        return (c >>> shift) & 0xFF;
    }

    private static int clamp255(int v) {
        return Math.max(0, Math.min(255, v));
    }
}
