package app.couchlab.tv.core;

/**
 * Original procedural ambient scenes. Each is a pure function of size and
 * time, so it can be rendered at any resolution, frozen for the home screen
 * background, and checked on the JVM.
 *
 * Budgets (per frame, 1080p): Low Tide ≈ 4 polygons of ~100 vertices and
 * three gradients; Strata ≈ 9 polygons; Embers ≈ 48 radial fills. No
 * per-pixel work happens in Java.
 */
public final class Scenes {
    private Scenes() {}

    public interface Scene {
        String id();

        String title();

        /** Shown next to the title in settings: Landscape, Abstract, Night or Minimal. */
        String category();

        /** @param t scene time in seconds, already scaled by the motion setting */
        void draw(Painter p, float w, float h, double t);
    }

    /**
     * A scene built from real depth layers, which can therefore offer
     * parallax: a slow camera movement that shifts near layers more than far
     * ones. Scenes without layers do not fake it.
     */
    public interface Layered {
        /** @param parallax 0 (off, identical to {@link Scene#draw}) to 1 (full) */
        void draw(Painter p, float w, float h, double t, float parallax);
    }

    public static boolean supportsParallax(String id) {
        return byId(id) instanceof Layered;
    }

    /** Draw a scene, with parallax where the scene has layers and it is enabled. */
    public static void draw(Scene s, Painter p, float w, float h, double t, boolean parallax) {
        if (parallax && s instanceof Layered) {
            ((Layered) s).draw(p, w, h, t, 1f);
        } else {
            s.draw(p, w, h, t);
        }
    }

    public static String categoryOf(String id) {
        if (IMAGES_ID.equals(id)) {
            return "Your images";
        }
        Scene s = byId(id);
        return s == null ? "" : s.category();
    }

    public static final String DEFAULT_ID = "low_tide";
    /** Images sent from the desktop app; drawn by the platform layer. */
    public static final String IMAGES_ID = "images";

    public static final Scene[] ALL = {new LowTide(), new Strata(), new Embers(), new Plain()};

    public static boolean isKnown(String id) {
        return IMAGES_ID.equals(id) || byId(id) != null;
    }

    public static Scene byId(String id) {
        for (Scene s : ALL) {
            if (s.id().equals(id)) {
                return s;
            }
        }
        return null;
    }

    public static String titleOf(String id) {
        if (IMAGES_ID.equals(id)) {
            return "Your images";
        }
        Scene s = byId(id);
        return s == null ? id : s.title();
    }

    /** Scale factor so motion speeds and sizes are defined at 1080p. */
    static float unit(float h) {
        return h / 1080f;
    }

    // ------------------------------------------------------------- Low tide

    /** Dusk over layered hills and still water; slow parallax and a drifting light. */
    static final class LowTide implements Scene, Layered {
        private static final int[] RIDGE_COLORS = {0xFF3B5265, 0xFF2A3D4F, 0xFF1A2938, 0xFF0C1520};
        private static final float[] RIDGE_BASE = {0.60f, 0.645f, 0.70f, 0.77f};
        /** Distant ranges are taller and more jagged; the shore in front is low. */
        private static final float[] RIDGE_AMP = {0.17f, 0.12f, 0.085f, 0.05f};
        private static final float[] RIDGE_SCALE = {0.16f, 0.22f, 0.3f, 0.42f};
        /** Pixels per second at 1080p; further layers move slower. */
        private static final float[] RIDGE_SPEED = {1.5f, 3f, 5.5f, 9f};
        private static final float WATER = 0.80f;

        public String id() {
            return "low_tide";
        }

        public String title() {
            return "Low tide";
        }

        public String category() {
            return "Landscape";
        }

        public void draw(Painter p, float w, float h, double t) {
            draw(p, w, h, t, 0f);
        }

        /**
         * Camera position for parallax, each axis in -1..1. Periods of a few
         * minutes (in scene time) keep the movement below what reads as motion
         * of the picture itself.
         */
        static float[] camera(double t) {
            return new float[] {(float) Math.sin(t / 173.0), (float) Math.sin(t / 229.0 + 1.3)};
        }

        /** Share of the camera movement a layer follows: the sky least, the nearest ridge most. */
        static float depth(int layer) {
            return layer < 0 ? 0.08f : (layer + 1) / (float) RIDGE_COLORS.length;
        }

        public void draw(Painter p, float w, float h, double t, float parallax) {
            float u = unit(h);
            float[] cam = camera(t);
            float px = cam[0] * Math.max(0f, Math.min(1f, parallax));
            float py = cam[1] * Math.max(0f, Math.min(1f, parallax));
            // A 40-minute cycle shifts the light between blue hour and a warmer dusk.
            float warmth = (float) (0.5 + 0.5 * Math.sin(t / (40 * 60) * Math.PI * 2));
            int horizon = Colors.lerp(0xFF6F8794, 0xFFB98F78, warmth);
            p.verticalGradient(0, 0, w, h * WATER,
                    new int[] {0xFF0A1322, 0xFF1A2D42, Colors.lerp(0xFF3E596C, 0xFF6A6474, warmth), horizon},
                    new float[] {0f, 0.45f, 0.82f, 1f});

            float glowX = (float) (w * (0.66 + 0.04 * Math.sin(t / 900.0))) + px * depth(-1) * w * 0.02f;
            float glowY = h * 0.38f + py * depth(-1) * h * 0.01f;
            p.radial(glowX, glowY, h * 0.42f, Colors.withAlpha(Colors.lerp(0xFFF2D2B0, 0xFFD9E6EE, 1 - warmth), 0.34f), 0x00000000);
            p.radial(glowX, glowY, h * 0.032f, 0xF2F4E8D6, 0x00F4E8D6);

            int n = 96;
            float[] xs = new float[n + 3];
            float[] ys = new float[n + 3];
            for (int layer = 0; layer < RIDGE_COLORS.length; layer++) {
                // Parallax moves the view over the ridge, so nearer ridges slide further.
                double offset = t * RIDGE_SPEED[layer] * u + px * depth(layer) * w * 0.02f;
                float lift = py * depth(layer) * h * 0.008f;
                float base = h * RIDGE_BASE[layer] + lift;
                float amp = h * RIDGE_AMP[layer];
                float minY = h;
                for (int i = 0; i <= n; i++) {
                    float x = w * i / n;
                    double nx = (x + offset) / (w * RIDGE_SCALE[layer]) + layer * 13.7;
                    double n0 = Noise.fractal(nx, 101 + layer, 4);
                    // Squaring sharpens peaks and widens valleys, which reads as mountains rather than waves.
                    // The shoreline stays at the waterline whatever the camera does.
                    float y = Math.min(h * WATER, base - (float) (n0 * n0 * 1.6 * amp));
                    xs[i] = x;
                    ys[i] = y;
                    minY = Math.min(minY, y);
                }
                float bottom = h * WATER;
                xs[n + 1] = w;
                ys[n + 1] = bottom;
                xs[n + 2] = 0;
                ys[n + 2] = bottom;
                // Aerial perspective: each ridge fades towards the horizon colour at its top.
                int top = Colors.lerp(RIDGE_COLORS[layer], horizon, 0.35f - layer * 0.08f);
                p.polygon(xs, ys, n + 3, top, RIDGE_COLORS[layer], minY, bottom);
            }

            // Water mirrors the sky darkly, with the light reflected as a broken column.
            p.verticalGradient(0, h * WATER, w, h,
                    new int[] {Colors.lerp(horizon, 0xFF0C1520, 0.72f), 0xFF070D16}, new float[] {0f, 1f});
            p.save();
            p.clip(0, h * WATER, w, h);
            p.radial(glowX, h * WATER, h * 0.16f, Colors.withAlpha(0xFFF0DCC4, 0.10f), 0x00000000);
            p.restore();
            for (int i = 0; i < 14; i++) {
                float depth = i / 14f;
                float y = h * WATER + (h * (1 - WATER)) * (0.06f + depth * 0.9f);
                double flicker = Noise.value(t * 0.2 + i * 3.1, 7);
                double jitter = Noise.value(t * 0.05 + i * 1.7, 8) - 0.5;
                float half = (float) (w * (0.012 + 0.04 * flicker) * (1 - depth * 0.6));
                float cx = glowX + (float) (jitter * w * 0.03);
                float a = (float) (0.06 + 0.22 * flicker) * (1 - depth * 0.85f);
                p.line(cx - half, y, cx + half, y, Math.max(1f, 1.6f * u), Colors.withAlpha(0xFFF0DCC4, a));
            }
        }
    }

    // --------------------------------------------------------------- Strata

    /** Sediment-like bands that breathe slowly, nearer bands moving more. */
    static final class Strata implements Scene {
        private static final int[] BANDS = {
            0xFF1B2A33, 0xFF2D3F45, 0xFF4F5B52, 0xFF7A6E57, 0xFF9C7F5E, 0xFF6E4E3E, 0xFF45343A, 0xFF2B2532, 0xFF16161F
        };

        public String id() {
            return "strata";
        }

        public String title() {
            return "Strata";
        }

        public String category() {
            return "Abstract";
        }

        public void draw(Painter p, float w, float h, double t) {
            p.rect(0, 0, w, h, 0xFF101820);
            int n = 80;
            int bands = BANDS.length;
            float[] prevY = new float[n + 1];
            for (int i = 0; i <= n; i++) {
                prevY[i] = -h * 0.05f;
            }
            float[] xs = new float[2 * (n + 1)];
            float[] ys = new float[2 * (n + 1)];
            for (int b = 0; b < bands; b++) {
                float base = h * (0.08f + 0.105f * b);
                float amp = h * (0.035f + 0.006f * b);
                double phase = t * (0.004 + 0.0025 * b);
                float[] curY = new float[n + 1];
                float minY = h;
                float maxY = 0;
                for (int i = 0; i <= n; i++) {
                    float x = w * i / n;
                    double nx = x / (w * 0.42) + phase + b * 5.3;
                    float y = base + (float) ((Noise.fractal(nx, 31 + b, 3) - 0.5) * 2 * amp);
                    // Bands never cross: keep at least a hairline below the previous edge.
                    y = Math.max(y, prevY[i] + h * 0.012f);
                    curY[i] = b == bands - 1 ? h : y;
                    minY = Math.min(minY, prevY[i]);
                    maxY = Math.max(maxY, curY[i]);
                }
                int k = 0;
                for (int i = 0; i <= n; i++) {
                    xs[k] = w * i / n;
                    ys[k++] = prevY[i];
                }
                for (int i = n; i >= 0; i--) {
                    xs[k] = w * i / n;
                    ys[k++] = curY[i];
                }
                int c = BANDS[b];
                p.polygon(xs, ys, k, Colors.lerp(c, 0xFFE8DCC8, 0.10f), Colors.lerp(c, 0xFF000000, 0.25f), Math.max(0, minY), maxY);
                prevY = curY;
            }
            // A soft side light gives the bands depth.
            p.radial(w * 0.18f, h * 0.2f, h * 0.9f, 0x26F3E2C6, 0x00F3E2C6);
        }
    }

    // --------------------------------------------------------------- Embers

    /** A few warm sparks rising slowly through the dark. */
    static final class Embers implements Scene {
        static final int COUNT = 48;

        public String id() {
            return "embers";
        }

        public String title() {
            return "Night embers";
        }

        public String category() {
            return "Night";
        }

        public void draw(Painter p, float w, float h, double t) {
            float u = unit(h);
            p.verticalGradient(0, 0, w, h, new int[] {0xFF07090F, 0xFF120E12, 0xFF24140F}, new float[] {0f, 0.6f, 1f});
            p.radial(w * 0.5f, h * 1.05f, h * 0.75f, 0x40C46A2E, 0x00C46A2E);
            for (int i = 0; i < COUNT; i++) {
                double r1 = Noise.value(i * 1.37, 11);
                double r2 = Noise.value(i * 2.11, 12);
                double r3 = Noise.value(i * 3.07, 13);
                float speed = (float) (6 + 14 * r2) * u;
                float travel = h * 1.2f;
                float y = (float) (h * 1.1 - ((t * speed + r1 * travel) % travel));
                float x = (float) (w * r3 + Math.sin(t * 0.15 + i) * 18 * u);
                float size = (float) (2 + 6 * r1) * u;
                // Fade in near the bottom and out towards the top.
                float life = Math.max(0f, Math.min(1f, (h * 1.1f - y) / (h * 0.25f))) * Math.max(0f, Math.min(1f, y / (h * 0.45f)));
                float flicker = (float) (0.65 + 0.35 * Noise.value(t * 0.8 + i * 7.0, 14));
                float a = life * flicker;
                if (a <= 0.01f) {
                    continue;
                }
                p.radial(x, y, size * 6, Colors.withAlpha(0xFFE38A3E, 0.18f * a), 0x00E38A3E);
                p.radial(x, y, size, Colors.withAlpha(0xFFFFD9A0, 0.9f * a), Colors.withAlpha(0xFFE38A3E, 0f));
            }
        }
    }

    // ---------------------------------------------------------------- Plain

    /** The cheapest scene: a static gradient. */
    static final class Plain implements Scene {
        public String id() {
            return "plain";
        }

        public String title() {
            return "Plain";
        }

        public String category() {
            return "Minimal";
        }

        public void draw(Painter p, float w, float h, double t) {
            p.verticalGradient(0, 0, w, h, new int[] {0xFF131D2C, Colors.NIGHT, 0xFF0A0F18}, new float[] {0f, 0.55f, 1f});
            p.radial(w * 0.5f, h * 1.1f, h * 0.9f, 0x228CC4D4, 0x008CC4D4);
        }
    }

    // --------------------------------------------------------------- Images

    /**
     * Cover-fit image with a slow push-in and drift ("Ken Burns"). Motion is
     * limited to 6% zoom so it never feels like a video.
     */
    public static void drawImage(Painter p, Object image, int iw, int ih, float w, float h, double t, int alpha) {
        if (iw <= 0 || ih <= 0) {
            return;
        }
        float cover = Math.max(w / iw, h / ih);
        double cycle = (Math.sin(t / 45.0) + 1) / 2;
        float zoom = (float) (1.0 + 0.06 * cycle);
        float dw = iw * cover * zoom;
        float dh = ih * cover * zoom;
        float dx = (float) ((w - dw) / 2 + Math.sin(t / 70.0) * (dw - w) / 2 * 0.8);
        float dy = (h - dh) / 2;
        p.image(image, dx, dy, dx + dw, dy + dh, alpha);
    }
}
