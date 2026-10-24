package app.couchlab.tv.core;

/**
 * The drawing operations Couchlab's renderers need. The Android app
 * implements it on {@code android.graphics.Canvas}; the JVM test suite
 * implements it on Java2D to check and preview the same drawing code.
 *
 * Colours are ARGB ints. Coordinates are pixels.
 */
public interface Painter {
    int ALIGN_LEFT = 0;
    int ALIGN_CENTER = 1;
    int ALIGN_RIGHT = 2;

    void rect(float l, float t, float r, float b, int argb);

    void roundRect(float l, float t, float r, float b, float radius, int argb);

    /** Fill a rectangle with a vertical gradient; {@code stops} ascend from 0 to 1. */
    void verticalGradient(float l, float t, float r, float b, int[] colors, float[] stops);

    /** Fill a circle with a radial gradient from {@code center} to {@code edge}. */
    void radial(float cx, float cy, float radius, int center, int edge);

    /**
     * Fill a polygon with a vertical gradient from {@code top} at {@code yTop}
     * to {@code bottom} at {@code yBottom}.
     */
    void polygon(float[] xs, float[] ys, int n, int top, int bottom, float yTop, float yBottom);

    void line(float x1, float y1, float x2, float y2, float width, int argb);

    /** Draw an image handle produced by the platform, scaled into the rectangle. */
    void image(Object image, float l, float t, float r, float b, int alpha);

    void text(String s, float x, float baseline, float size, int argb, boolean bold, int align);

    float textWidth(String s, float size, boolean bold);

    void save();

    void restore();

    void clip(float l, float t, float r, float b);

    /** Intersect the clip with a rounded rectangle. */
    void clipRound(float l, float t, float r, float b, float radius);

    void translate(float dx, float dy);

    void scale(float s, float px, float py);
}
