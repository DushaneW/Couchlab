package app.couchlab.tv.core;

import java.util.List;

/**
 * Draws the home screen foreground. The background (a frozen ambient scene)
 * is drawn by the platform from a cached bitmap before this runs.
 *
 * Layout is defined in fractions of the screen height so it is identical at
 * 1080p and 2160p; horizontal margins keep content inside the 5% title-safe
 * area that some TVs still overscan.
 */
public final class HomeRenderer {
    private HomeRenderer() {}

    public static final float MARGIN_X = 0.07f;
    public static final float TOP = 0.255f;
    public static final float FOCUS_SCALE = 0.09f;

    /** Animation and transient state supplied by the view each frame. */
    public static final class Frame {
        public float scrollY;
        /** 0..1 progress of the latest focus change. */
        public float focusT = 1f;
        public int prevRow = -1;
        public int prevCol = -1;
        public String time;
        public String date;
        public String message;
    }

    public static int columnsFor(float w, float h) {
        // Six banners across at 16:9 screens; fewer on unusually narrow ones.
        return Math.max(3, Math.min(7, Math.round(6f * (w / h) / (16f / 9f))));
    }

    public static float gap(float h) {
        return h * 0.026f;
    }

    public static float tileWidth(float w, float h, int columns) {
        return (w - 2 * w * MARGIN_X - (columns - 1) * gap(h)) / columns;
    }

    public static float tileHeight(float w, float h, int columns) {
        return tileWidth(w, h, columns) * 9f / 16f;
    }

    public static float rowTitleSpace(float h) {
        return h * 0.052f;
    }

    public static float labelSpace(float h) {
        return h * 0.058f;
    }

    /** Top of each row in content coordinates (before scrolling). */
    public static float[] rowTops(List<HomeModel.Row> rows, float w, float h, int columns) {
        float[] tops = new float[rows.size()];
        float y = h * TOP;
        float th = tileHeight(w, h, columns);
        for (int r = 0; r < rows.size(); r++) {
            HomeModel.Row row = rows.get(r);
            if (row.title != null) {
                y += rowTitleSpace(h);
            }
            tops[r] = y;
            y += Math.max(th, row.tiles.isEmpty() ? h * 0.06f : th) + labelSpace(h);
            if (r + 1 < rows.size() && rows.get(r + 1).title != null) {
                y += h * 0.03f;
            }
        }
        return tops;
    }

    /** Scroll offset that keeps the focused row fully visible. */
    public static float targetScroll(HomeModel m, float w, float h, int columns, float current) {
        if (m.grid.isEmpty()) {
            return 0;
        }
        float[] tops = rowTops(m.rows(), w, h, columns);
        int r = m.grid.row();
        float th = tileHeight(w, h, columns);
        float titleTop = tops[r] - (m.rows().get(r).title != null ? rowTitleSpace(h) : 0);
        float bottom = tops[r] + th + labelSpace(h);
        float viewTop = h * TOP;
        float viewBottom = h * 0.95f;
        float s = current;
        if (titleTop - s < viewTop) {
            s = titleTop - viewTop;
        }
        if (bottom - s > viewBottom) {
            s = bottom - viewBottom;
        }
        return Math.max(0, s);
    }

    static float ease(float t) {
        t = Math.max(0, Math.min(1, t));
        return 1 - (1 - t) * (1 - t) * (1 - t);
    }

    public static void draw(Painter p, float w, float h, HomeModel m, Frame f) {
        int columns = HomeRenderer.columnsFor(w, h);
        float mx = w * MARGIN_X;

        // Legibility scrim over the background scene.
        p.verticalGradient(0, 0, w, h, new int[] {0x8C05080D, 0x4005080D, 0xB305080D}, new float[] {0f, 0.35f, 1f});

        if (f.time != null) {
            p.text(f.time, mx, h * 0.135f, h * 0.072f, Colors.INK, true, Painter.ALIGN_LEFT);
        }
        if (f.date != null) {
            p.text(f.date, mx, h * 0.18f, h * 0.03f, Colors.INK_MUTED, false, Painter.ALIGN_LEFT);
        }

        List<HomeModel.Row> rows = m.rows();
        float[] tops = rowTops(rows, w, h, columns);
        float tw = tileWidth(w, h, columns);
        float th = tileHeight(w, h, columns);
        float gap = gap(h);
        float e = ease(f.focusT);

        p.save();
        p.clip(0, h * (TOP - 0.01f), w, h);
        p.translate(0, -f.scrollY);
        for (int r = 0; r < rows.size(); r++) {
            HomeModel.Row row = rows.get(r);
            float y = tops[r];
            if (y - f.scrollY > h * 1.05f || y + th - f.scrollY < h * (TOP - 0.1f)) {
                continue;
            }
            if (row.title != null) {
                p.text(row.title, mx, y - h * 0.018f, h * 0.03f, Colors.INK_MUTED, true, Painter.ALIGN_LEFT);
            }
            if (row.tiles.isEmpty()) {
                p.text("No apps found. Apps that can be opened from the TV home screen appear here.", mx,
                        y + h * 0.035f, h * 0.028f, Colors.INK_MUTED, false, Painter.ALIGN_LEFT);
                continue;
            }
            for (int c = 0; c < row.tiles.size(); c++) {
                boolean focused = r == m.grid.row() && c == m.grid.column();
                boolean previous = r == f.prevRow && c == f.prevCol && !focused;
                float amount = focused ? e : previous ? 1 - e : 0;
                drawTile(p, row.tiles.get(c), mx + c * (tw + gap), y, tw, th, h, amount,
                        focused && m.mode() == HomeModel.Mode.MOVE);
            }
        }
        p.restore();

        String hint = m.mode() == HomeModel.Mode.MOVE
                ? "Left and right to move, Down to unpin, OK when done"
                : null;
        String message = f.message != null ? f.message : hint;
        if (message != null) {
            float size = h * 0.028f;
            float tw2 = p.textWidth(message, size, false);
            float cx = w / 2;
            float by = h * 0.94f;
            p.roundRect(cx - tw2 / 2 - size, by - size * 1.6f, cx + tw2 / 2 + size, by + size * 0.8f, size * 0.4f, 0xE6111A27);
            p.text(message, cx, by, size, Colors.INK, false, Painter.ALIGN_CENTER);
        }
    }

    /**
     * @param focus 0 = resting, 1 = fully focused (lifted, lit, labelled)
     */
    static void drawTile(Painter p, HomeModel.Tile t, float x, float y, float tw, float th, float h, float focus,
            boolean moving) {
        float grow = 1 + FOCUS_SCALE * focus;
        float cx = x + tw / 2;
        float cy = y + th / 2;
        float l = cx - tw * grow / 2;
        float r = cx + tw * grow / 2;
        float top = cy - th * grow / 2;
        float b = cy + th * grow / 2;
        float radius = h * 0.006f;

        if (focus > 0) {
            p.radial(cx, b, tw * 0.75f, Colors.withAlpha(Colors.LAMP, 0.16f * focus), 0x00000000);
        }
        if (t.banner != null && !t.bannerIsIcon) {
            p.save();
            p.clipRound(l, top, r, b, radius);
            p.image(t.banner, l, top, r, b, 255);
            p.restore();
        } else {
            drawGeneratedTile(p, t, l, top, r, b, radius, h);
        }
        // Resting tiles recede so the focused one reads from across the room.
        float shade = 0.38f * (1 - focus);
        if (shade > 0.01f) {
            p.roundRect(l, top, r, b, radius, Colors.withAlpha(0xFF05080D, shade));
        }
        if (focus > 0) {
            float bar = Math.max(3f, h * 0.0045f);
            float inset = (r - l) * (1 - focus) / 2;
            p.roundRect(l + inset, b + bar * 1.6f, r - inset, b + bar * 2.6f, bar / 2, moving ? Colors.GLOW : Colors.LAMP);
        }
        float size = h * 0.025f;
        String label = fit(p, t.label, r - l, size, focus > 0.5f);
        int color = Colors.lerp(Colors.withAlpha(Colors.INK_MUTED, 0.85f), Colors.INK, focus);
        p.text(label, l, b + h * 0.043f, size, color, focus > 0.5f, Painter.ALIGN_LEFT);
    }

    /** Muted tones for generated tiles; chosen per app so tiles are distinguishable. */
    private static final int[] TILE_TONES = {0xFF234A50, 0xFF3D2F4A, 0xFF2B3A5C, 0xFF4A4A2E, 0xFF5A3428, 0xFF2E3A44};

    /**
     * Tile for apps without a banner (a large initial, like a book spine) and
     * for Couchlab's own tiles (a drawn glyph). The full name is the label below.
     */
    static void drawGeneratedTile(Painter p, HomeModel.Tile t, float l, float top, float r, float b, float radius, float h) {
        int tone = TILE_TONES[(t.id.hashCode() & 0x7FFFFFFF) % TILE_TONES.length];
        if (t.kind != HomeModel.Kind.APP) {
            tone = 0xFF1C2A3C;
        }
        p.save();
        p.clipRound(l, top, r, b, radius);
        p.verticalGradient(l, top, r, b, new int[] {Colors.lerp(tone, 0xFFFFFFFF, 0.10f), Colors.lerp(tone, 0xFF000000, 0.30f)},
                new float[] {0f, 1f});
        float w = r - l;
        float ht = b - top;
        switch (t.kind) {
            case AMBIENT:
                glyphHills(p, l, top, w, ht);
                break;
            case SETTINGS:
                glyphSliders(p, l, top, w, ht);
                break;
            case SYSTEM_SETTINGS:
                glyphScreen(p, l, top, w, ht);
                break;
            default:
                if (t.banner != null) {
                    float s = ht * 0.62f;
                    p.image(t.banner, l + (w - s) / 2, top + (ht - s) / 2, l + (w + s) / 2, top + (ht + s) / 2, 255);
                } else {
                    String initial = t.label.isEmpty() ? "?" : t.label.substring(0, t.label.offsetByCodePoints(0, 1));
                    float size = ht * 1.05f;
                    p.text(initial, l + w * 0.06f, b + size * 0.12f, size, Colors.withAlpha(Colors.INK, 0.22f), true,
                            Painter.ALIGN_LEFT);
                }
        }
        p.restore();
    }

    private static void glyphHills(Painter p, float l, float t, float w, float h) {
        p.radial(l + w * 0.66f, t + h * 0.45f, h * 0.38f, 0x55F2D2B0, 0x00F2D2B0);
        float[] xs = {l, l + w * 0.3f, l + w * 0.55f, l + w * 0.8f, l + w, l + w, l};
        float[] ys = {t + h * 0.7f, t + h * 0.52f, t + h * 0.64f, t + h * 0.5f, t + h * 0.62f, t + h, t + h};
        p.polygon(xs, ys, xs.length, 0xFF2A3D4F, 0xFF0C1520, t + h * 0.5f, t + h);
    }

    private static void glyphSliders(Painter p, float l, float t, float w, float h) {
        float lw = Math.max(2f, h * 0.035f);
        for (int i = 0; i < 3; i++) {
            float y = t + h * (0.34f + 0.16f * i);
            p.line(l + w * 0.32f, y, l + w * 0.68f, y, lw, 0xCCE9F1F5);
            float kx = l + w * (0.4f + 0.12f * ((i * 2) % 3));
            p.radial(kx, y, h * 0.055f, Colors.LAMP, Colors.LAMP);
        }
    }

    private static void glyphScreen(Painter p, float l, float t, float w, float h) {
        float lw = Math.max(2f, h * 0.035f);
        float x0 = l + w * 0.34f;
        float x1 = l + w * 0.66f;
        float y0 = t + h * 0.3f;
        float y1 = t + h * 0.62f;
        p.line(x0, y0, x1, y0, lw, 0xCCE9F1F5);
        p.line(x1, y0, x1, y1, lw, 0xCCE9F1F5);
        p.line(x1, y1, x0, y1, lw, 0xCCE9F1F5);
        p.line(x0, y1, x0, y0, lw, 0xCCE9F1F5);
        p.line(l + w * 0.44f, t + h * 0.72f, l + w * 0.56f, t + h * 0.72f, lw, 0xCCE9F1F5);
    }

    /** Shorten text with an ellipsis so it fits {@code max} pixels. */
    public static String fit(Painter p, String s, float max, float size, boolean bold) {
        if (p.textWidth(s, size, bold) <= max) {
            return s;
        }
        int lo = 0;
        int hi = s.length();
        while (lo < hi) {
            int mid = (lo + hi + 1) / 2;
            if (p.textWidth(s.substring(0, mid) + "…", size, bold) <= max) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        return s.substring(0, lo).trim() + "…";
    }
}
