package app.couchlab.tv;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;

import app.couchlab.tv.core.Painter;

/** {@link Painter} on an Android {@link Canvas}. One instance per view; not thread-safe. */
final class CanvasPainter implements Painter {
    private static Typeface regular;
    private static Typeface bold;

    private Canvas canvas;
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint stroke = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint text = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private final Paint bitmapPaint = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Path path = new Path();
    private final RectF rect = new RectF();
    private final Rect irect = new Rect();

    CanvasPainter(Context context) {
        loadFonts(context);
        stroke.setStyle(Paint.Style.STROKE);
        stroke.setStrokeCap(Paint.Cap.ROUND);
    }

    /** Atkinson Hyperlegible (OFL) is bundled; system sans is the fallback. */
    private static synchronized void loadFonts(Context context) {
        if (regular != null) {
            return;
        }
        try {
            regular = Typeface.createFromAsset(context.getAssets(), "fonts/atkinson-regular.ttf");
            bold = Typeface.createFromAsset(context.getAssets(), "fonts/atkinson-bold.ttf");
        } catch (RuntimeException e) {
            // createFromAsset throws RuntimeException for a missing or unreadable asset.
            regular = Typeface.SANS_SERIF;
            bold = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD);
        }
    }

    CanvasPainter on(Canvas c) {
        canvas = c;
        return this;
    }

    @Override
    public void rect(float l, float t, float r, float b, int argb) {
        fill.setShader(null);
        fill.setColor(argb);
        canvas.drawRect(l, t, r, b, fill);
    }

    @Override
    public void roundRect(float l, float t, float r, float b, float radius, int argb) {
        fill.setShader(null);
        fill.setColor(argb);
        rect.set(l, t, r, b);
        canvas.drawRoundRect(rect, radius, radius, fill);
    }

    @Override
    public void verticalGradient(float l, float t, float r, float b, int[] colors, float[] stops) {
        fill.setColor(0xFFFFFFFF);
        fill.setShader(new LinearGradient(0, t, 0, b, colors, stops, Shader.TileMode.CLAMP));
        canvas.drawRect(l, t, r, b, fill);
        fill.setShader(null);
    }

    @Override
    public void radial(float cx, float cy, float radius, int center, int edge) {
        if (radius <= 0) {
            return;
        }
        fill.setColor(0xFFFFFFFF);
        if (center == edge) {
            fill.setShader(null);
            fill.setColor(center);
        } else {
            fill.setShader(new RadialGradient(cx, cy, radius, center, edge, Shader.TileMode.CLAMP));
        }
        canvas.drawCircle(cx, cy, radius, fill);
        fill.setShader(null);
    }

    @Override
    public void polygon(float[] xs, float[] ys, int n, int top, int bottom, float yTop, float yBottom) {
        if (n < 3) {
            return;
        }
        path.reset();
        path.moveTo(xs[0], ys[0]);
        for (int i = 1; i < n; i++) {
            path.lineTo(xs[i], ys[i]);
        }
        path.close();
        fill.setColor(0xFFFFFFFF);
        if (top == bottom || yBottom <= yTop) {
            fill.setShader(null);
            fill.setColor(top);
        } else {
            fill.setShader(new LinearGradient(0, yTop, 0, yBottom, top, bottom, Shader.TileMode.CLAMP));
        }
        canvas.drawPath(path, fill);
        fill.setShader(null);
    }

    @Override
    public void line(float x1, float y1, float x2, float y2, float width, int argb) {
        stroke.setColor(argb);
        stroke.setStrokeWidth(width);
        canvas.drawLine(x1, y1, x2, y2, stroke);
    }

    @Override
    public void image(Object image, float l, float t, float r, float b, int alpha) {
        if (image instanceof Bitmap) {
            Bitmap bm = (Bitmap) image;
            if (bm.isRecycled()) {
                return;
            }
            bitmapPaint.setAlpha(alpha);
            rect.set(l, t, r, b);
            canvas.drawBitmap(bm, null, rect, bitmapPaint);
        } else if (image instanceof Drawable) {
            // Drawables are shared with the package manager's cache; never mutate state other than bounds/alpha.
            Drawable d = (Drawable) image;
            irect.set(Math.round(l), Math.round(t), Math.round(r), Math.round(b));
            d.setBounds(irect);
            d.setAlpha(alpha);
            d.draw(canvas);
        }
    }

    private Paint textPaint(float size, int argb, boolean isBold, int align) {
        text.setTypeface(isBold ? bold : regular);
        text.setTextSize(size);
        text.setColor(argb);
        text.setTextAlign(align == ALIGN_CENTER ? Paint.Align.CENTER : align == ALIGN_RIGHT ? Paint.Align.RIGHT : Paint.Align.LEFT);
        return text;
    }

    @Override
    public void text(String s, float x, float baseline, float size, int argb, boolean isBold, int align) {
        canvas.drawText(s, x, baseline, textPaint(size, argb, isBold, align));
    }

    @Override
    public float textWidth(String s, float size, boolean isBold) {
        return textPaint(size, 0, isBold, ALIGN_LEFT).measureText(s);
    }

    @Override
    public void save() {
        canvas.save();
    }

    @Override
    public void restore() {
        canvas.restore();
    }

    @Override
    public void clip(float l, float t, float r, float b) {
        canvas.clipRect(l, t, r, b);
    }

    @Override
    public void clipRound(float l, float t, float r, float b, float radius) {
        path.reset();
        rect.set(l, t, r, b);
        path.addRoundRect(rect, radius, radius, Path.Direction.CW);
        canvas.clipPath(path);
    }

    @Override
    public void translate(float dx, float dy) {
        canvas.translate(dx, dy);
    }

    @Override
    public void scale(float s, float px, float py) {
        canvas.scale(s, s, px, py);
    }
}
