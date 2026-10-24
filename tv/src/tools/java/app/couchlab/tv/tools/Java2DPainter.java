package app.couchlab.tv.tools;

import java.awt.AlphaComposite;
import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Font;
import java.awt.FontFormatException;
import java.awt.Graphics2D;
import java.awt.LinearGradientPaint;
import java.awt.RadialGradientPaint;
import java.awt.RenderingHints;
import java.awt.geom.AffineTransform;
import java.awt.geom.Ellipse2D;
import java.awt.geom.Line2D;
import java.awt.geom.Path2D;
import java.awt.geom.Point2D;
import java.awt.geom.Rectangle2D;
import java.awt.geom.RoundRectangle2D;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.Deque;

import app.couchlab.tv.core.Painter;

/**
 * {@link Painter} on Java2D, used on the JVM to render the TV app's drawing
 * code for previews, generated launcher art, and tests. It is not the code
 * path used on Android ({@code CanvasPainter} is).
 */
public final class Java2DPainter implements Painter {
    private final Graphics2D g;
    private final Font regular;
    private final Font bold;
    private final Deque<Object[]> stack = new ArrayDeque<>();

    public Java2DPainter(Graphics2D g, File fontDir) {
        this.g = g;
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR);
        g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY);
        g.setRenderingHint(RenderingHints.KEY_FRACTIONALMETRICS, RenderingHints.VALUE_FRACTIONALMETRICS_ON);
        this.regular = load(new File(fontDir, "atkinson-regular.ttf"), Font.PLAIN);
        this.bold = load(new File(fontDir, "atkinson-bold.ttf"), Font.BOLD);
    }

    private static Font load(File f, int style) {
        try {
            return Font.createFont(Font.TRUETYPE_FONT, f);
        } catch (FontFormatException | IOException e) {
            throw new IllegalStateException("cannot load font " + f, e);
        }
    }

    private static Color c(int argb) {
        return new Color(argb, true);
    }

    @Override
    public void rect(float l, float t, float r, float b, int argb) {
        g.setPaint(c(argb));
        g.fill(new Rectangle2D.Float(l, t, r - l, b - t));
    }

    @Override
    public void roundRect(float l, float t, float r, float b, float radius, int argb) {
        g.setPaint(c(argb));
        g.fill(new RoundRectangle2D.Float(l, t, r - l, b - t, radius * 2, radius * 2));
    }

    @Override
    public void verticalGradient(float l, float t, float r, float b, int[] colors, float[] stops) {
        if (b <= t) {
            return;
        }
        Color[] cs = new Color[colors.length];
        for (int i = 0; i < cs.length; i++) {
            cs[i] = c(colors[i]);
        }
        g.setPaint(new LinearGradientPaint(new Point2D.Float(0, t), new Point2D.Float(0, b), strictly(stops), cs));
        g.fill(new Rectangle2D.Float(l, t, r - l, b - t));
    }

    /** Java2D requires strictly increasing stops. */
    private static float[] strictly(float[] stops) {
        float[] s = stops.clone();
        for (int i = 1; i < s.length; i++) {
            if (s[i] <= s[i - 1]) {
                s[i] = Math.min(1f, s[i - 1] + 1e-4f);
            }
        }
        return s;
    }

    @Override
    public void radial(float cx, float cy, float radius, int center, int edge) {
        if (radius <= 0) {
            return;
        }
        if (center == edge) {
            g.setPaint(c(center));
        } else {
            g.setPaint(new RadialGradientPaint(cx, cy, radius, new float[] {0f, 1f}, new Color[] {c(center), c(edge)}));
        }
        g.fill(new Ellipse2D.Float(cx - radius, cy - radius, radius * 2, radius * 2));
    }

    @Override
    public void polygon(float[] xs, float[] ys, int n, int top, int bottom, float yTop, float yBottom) {
        Path2D.Float p = new Path2D.Float();
        p.moveTo(xs[0], ys[0]);
        for (int i = 1; i < n; i++) {
            p.lineTo(xs[i], ys[i]);
        }
        p.closePath();
        if (top == bottom || yBottom <= yTop) {
            g.setPaint(c(top));
        } else {
            g.setPaint(new LinearGradientPaint(new Point2D.Float(0, yTop), new Point2D.Float(0, yBottom),
                    new float[] {0f, 1f}, new Color[] {c(top), c(bottom)}));
        }
        g.fill(p);
    }

    @Override
    public void line(float x1, float y1, float x2, float y2, float width, int argb) {
        g.setPaint(c(argb));
        g.setStroke(new BasicStroke(width, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
        g.draw(new Line2D.Float(x1, y1, x2, y2));
    }

    @Override
    public void image(Object image, float l, float t, float r, float b, int alpha) {
        if (!(image instanceof BufferedImage)) {
            return;
        }
        java.awt.Composite old = g.getComposite();
        g.setComposite(AlphaComposite.getInstance(AlphaComposite.SRC_OVER, alpha / 255f));
        BufferedImage img = (BufferedImage) image;
        AffineTransform at = new AffineTransform();
        at.translate(l, t);
        at.scale((r - l) / img.getWidth(), (b - t) / img.getHeight());
        g.drawImage(img, at, null);
        g.setComposite(old);
    }

    private Font font(float size, boolean isBold) {
        return (isBold ? bold : regular).deriveFont(size);
    }

    @Override
    public void text(String s, float x, float baseline, float size, int argb, boolean isBold, int align) {
        Font f = font(size, isBold);
        g.setFont(f);
        g.setPaint(c(argb));
        float w = (float) f.getStringBounds(s, g.getFontRenderContext()).getWidth();
        float dx = align == ALIGN_CENTER ? -w / 2 : align == ALIGN_RIGHT ? -w : 0;
        g.drawString(s, x + dx, baseline);
    }

    @Override
    public float textWidth(String s, float size, boolean isBold) {
        return (float) font(size, isBold).getStringBounds(s, g.getFontRenderContext()).getWidth();
    }

    @Override
    public void save() {
        stack.push(new Object[] {g.getTransform(), g.getClip()});
    }

    @Override
    public void restore() {
        Object[] s = stack.pop();
        g.setTransform((AffineTransform) s[0]);
        g.setClip((java.awt.Shape) s[1]);
    }

    @Override
    public void clip(float l, float t, float r, float b) {
        g.clip(new Rectangle2D.Float(l, t, r - l, b - t));
    }

    @Override
    public void clipRound(float l, float t, float r, float b, float radius) {
        g.clip(new RoundRectangle2D.Float(l, t, r - l, b - t, radius * 2, radius * 2));
    }

    @Override
    public void translate(float dx, float dy) {
        g.translate(dx, dy);
    }

    @Override
    public void scale(float s, float px, float py) {
        g.translate(px, py);
        g.scale(s, s);
        g.translate(-px, -py);
    }
}
