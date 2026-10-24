package app.couchlab.tv.core;

import java.util.ArrayList;
import java.util.List;

/** Records draw calls and checks every coordinate is finite. Text width is 0.5 × size per char. */
final class RecordingPainter implements Painter {
    static final class Op {
        final String kind;
        final float[] v;
        final String text;
        final int color;

        Op(String kind, String text, int color, float... v) {
            this.kind = kind;
            this.text = text;
            this.color = color;
            this.v = v;
        }
    }

    final List<Op> ops = new ArrayList<>();
    int depth;

    private void add(String kind, String text, int color, float... v) {
        for (float f : v) {
            if (Float.isNaN(f) || Float.isInfinite(f)) {
                throw new AssertionError(kind + " with non-finite coordinate");
            }
        }
        ops.add(new Op(kind, text, color, v));
    }

    List<Op> of(String kind) {
        List<Op> out = new ArrayList<>();
        for (Op o : ops) {
            if (o.kind.equals(kind)) {
                out.add(o);
            }
        }
        return out;
    }

    public void rect(float l, float t, float r, float b, int argb) { add("rect", null, argb, l, t, r, b); }
    public void roundRect(float l, float t, float r, float b, float radius, int argb) { add("roundRect", null, argb, l, t, r, b, radius); }
    public void verticalGradient(float l, float t, float r, float b, int[] colors, float[] stops) {
        if (colors.length != stops.length || colors.length < 2) throw new AssertionError("gradient stops");
        for (int i = 1; i < stops.length; i++) if (stops[i] < stops[i - 1]) throw new AssertionError("stops not ascending");
        add("gradient", null, colors[0], l, t, r, b);
    }
    public void radial(float cx, float cy, float radius, int center, int edge) { add("radial", null, center, cx, cy, radius); }
    public void polygon(float[] xs, float[] ys, int n, int top, int bottom, float yTop, float yBottom) {
        float[] all = new float[2 * n + 2];
        for (int i = 0; i < n; i++) { all[2 * i] = xs[i]; all[2 * i + 1] = ys[i]; }
        all[2 * n] = yTop; all[2 * n + 1] = yBottom;
        add("polygon", null, top, all);
    }
    public void line(float x1, float y1, float x2, float y2, float width, int argb) { add("line", null, argb, x1, y1, x2, y2, width); }
    public void image(Object image, float l, float t, float r, float b, int alpha) { add("image", null, alpha, l, t, r, b); }
    public void text(String s, float x, float baseline, float size, int argb, boolean bold, int align) { add("text", s, argb, x, baseline, size); }
    public float textWidth(String s, float size, boolean bold) { return s.length() * size * 0.5f; }
    public void save() { depth++; }
    public void restore() { if (--depth < 0) throw new AssertionError("restore without save"); }
    public void clip(float l, float t, float r, float b) { add("clip", null, 0, l, t, r, b); }
    public void clipRound(float l, float t, float r, float b, float radius) { add("clip", null, 0, l, t, r, b); }
    public void translate(float dx, float dy) { add("translate", null, 0, dx, dy); }
    public void scale(float s, float px, float py) { add("scale", null, 0, s, px, py); }
}
