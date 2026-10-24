package app.couchlab.tv.core;

import java.util.ArrayList;
import java.util.List;

/**
 * The settings screen as a vertical list of options. Up/Down chooses an
 * option, Left/Right (or OK) changes its value. Values apply immediately.
 */
public final class SettingsModel {
    public enum Id {
        SCENE, PLAYLIST, ROTATE, MOTION, PARALLAX, BRIGHTNESS, CLOCK, CLOCK_SIZE, CLOCK_POSITION, CLOCK_SCRIM, QUALITY,
        HOME, PREVIEW
    }

    /** Rows visible at once; the list scrolls to keep the focused row in view. */
    static final int VISIBLE_ROWS = 9;

    public static final class Option {
        public final Id id;
        public final String label;
        public final String value;
        public final String help;

        Option(Id id, String label, String value, String help) {
            this.id = id;
            this.label = label;
            this.value = value;
            this.help = help;
        }
    }

    public final AmbientSettings ambient;
    public boolean homeOffered;
    public int imageCount;
    private int focus;

    public SettingsModel(AmbientSettings ambient, boolean homeOffered, int imageCount) {
        this.ambient = ambient;
        this.homeOffered = homeOffered;
        this.imageCount = imageCount;
    }

    public int focus() {
        return focus;
    }

    public List<Option> options() {
        List<Option> o = new ArrayList<>();
        String category = Scenes.categoryOf(ambient.sceneId);
        o.add(new Option(Id.SCENE, "Scene", Scenes.titleOf(ambient.sceneId),
                Scenes.IMAGES_ID.equals(ambient.sceneId)
                        ? (imageCount == 0
                                ? "No images yet. Send some from Couchlab on your computer (TV app → Send a wallpaper)."
                                : imageCount + (imageCount == 1 ? " image" : " images") + " from your computer.")
                        : category + ". Used for the screensaver and behind the home screen."));
        o.add(new Option(Id.PLAYLIST, "Rotate scenes", ambient.playlist.label,
                ambient.playlist == AmbientSettings.Playlist.OFF ? "Off: always the scene chosen above."
                        : ambient.playlist == AmbientSettings.Playlist.SCENES_AND_IMAGES && imageCount == 0
                                ? "No images yet, so only the built-in scenes rotate."
                                : "The screensaver changes scene on a fixed schedule."));
        o.add(new Option(Id.ROTATE, "Change every", ambient.rotateMinutes + " min",
                ambient.playlist == AmbientSettings.Playlist.OFF ? "Only used when rotating scenes."
                        : "How long each scene stays."));
        o.add(new Option(Id.MOTION, "Motion", ambient.motion.label,
                ambient.motion == AmbientSettings.Motion.OFF ? "The picture stays still; only the clock changes."
                        : "Movement is slow by design. Still uses the least power."));
        boolean layered = Scenes.supportsParallax(ambient.sceneId);
        o.add(new Option(Id.PARALLAX, "Depth movement", layered ? (ambient.parallax ? "On" : "Off") : "Not for this scene",
                layered ? "The near hills drift a little more than the far ones, like looking out of a window."
                        : "Only scenes made of real layers (Low tide) can do this."));
        o.add(new Option(Id.BRIGHTNESS, "Brightness", Math.round(ambient.brightness * 100) + "%",
                "Caps how bright the ambient picture can get, for dark rooms and OLED panels."));
        o.add(new Option(Id.CLOCK, "Clock", ambient.clock ? "On" : "Off",
                "The clock moves slightly every few minutes to avoid burn-in."));
        o.add(new Option(Id.CLOCK_SIZE, "Clock size", ambient.clockSize.label,
                ambient.clock ? "Large is readable from across the room." : "The clock is off."));
        o.add(new Option(Id.CLOCK_POSITION, "Clock position", ambient.clockPosition.label,
                ambient.clock ? "It still moves a little within this area." : "The clock is off."));
        o.add(new Option(Id.CLOCK_SCRIM, "Clock backdrop", ambient.clockScrim ? "On" : "Off",
                "A soft shadow behind the clock, for bright images."));
        o.add(new Option(Id.QUALITY, "Rendering", ambient.quality.label,
                ambient.quality == AmbientSettings.Quality.AUTO
                        ? (ambient.degraded ? "Automatic: switched to low power because this TV drew frames too slowly."
                                : "Automatic: full quality, switching to low power if the picture would stutter.")
                        : ambient.quality == AmbientSettings.Quality.LOW_POWER
                                ? "Half resolution and at most 15 frames per second."
                                : "Always full quality, even if frames are late."));
        o.add(new Option(Id.HOME, "Offer Couchlab as home screen", homeOffered ? "On" : "Off",
                homeOffered
                        ? "Press Home and choose Couchlab, or select it on your computer. To go back: Settings → Apps → "
                                + "Default apps → Home app, or turn this off."
                        : "Off: the TV's own home screen is untouched."));
        o.add(new Option(Id.PREVIEW, "Show ambient now", "", "Press OK. Press Back to return."));
        return o;
    }

    public boolean moveFocus(int delta) {
        int n = options().size();
        int next = Math.max(0, Math.min(n - 1, focus + delta));
        boolean moved = next != focus;
        focus = next;
        return moved;
    }

    /**
     * Change the focused option by {@code delta} steps (OK counts as +1).
     *
     * @return the option that changed, or null
     */
    public Id change(int delta) {
        Id id = options().get(focus).id;
        switch (id) {
            case SCENE: {
                String[] ids = sceneIds();
                int i = indexOf(ids, ambient.sceneId);
                ambient.sceneId = ids[mod(i + delta, ids.length)];
                return id;
            }
            case MOTION: {
                AmbientSettings.Motion[] m = AmbientSettings.Motion.values();
                ambient.motion = m[mod(ambient.motion.ordinal() + delta, m.length)];
                return id;
            }
            case BRIGHTNESS: {
                float[] steps = AmbientSettings.BRIGHTNESS_STEPS;
                int i = 0;
                for (int k = 0; k < steps.length; k++) {
                    if (Math.abs(steps[k] - ambient.brightness) < 0.01f) {
                        i = k;
                    }
                }
                // Right makes it dimmer: the list goes from 100% down.
                ambient.brightness = steps[mod(i + delta, steps.length)];
                return id;
            }
            case PLAYLIST:
                ambient.playlist = cycle(AmbientSettings.Playlist.values(), ambient.playlist, delta);
                return id;
            case ROTATE: {
                int[] steps = AmbientSettings.ROTATE_MINUTES;
                int i = 0;
                for (int k = 0; k < steps.length; k++) {
                    if (steps[k] == ambient.rotateMinutes) {
                        i = k;
                    }
                }
                ambient.rotateMinutes = steps[mod(i + delta, steps.length)];
                return id;
            }
            case PARALLAX:
                if (!Scenes.supportsParallax(ambient.sceneId)) {
                    return null;
                }
                ambient.parallax = !ambient.parallax;
                return id;
            case CLOCK:
                ambient.clock = !ambient.clock;
                return id;
            case CLOCK_SIZE:
                ambient.clockSize = cycle(AmbientSettings.ClockSize.values(), ambient.clockSize, delta);
                return id;
            case CLOCK_POSITION:
                ambient.clockPosition = cycle(AmbientSettings.ClockPosition.values(), ambient.clockPosition, delta);
                return id;
            case CLOCK_SCRIM:
                ambient.clockScrim = !ambient.clockScrim;
                return id;
            case QUALITY:
                ambient.quality = cycle(AmbientSettings.Quality.values(), ambient.quality, delta);
                // Choosing Automatic again gives the TV a fresh chance at full quality.
                ambient.degraded = false;
                return id;
            case HOME:
                homeOffered = !homeOffered;
                return id;
            case PREVIEW:
                return delta > 0 ? id : null;
            default:
                return null;
        }
    }

    static String[] sceneIds() {
        String[] ids = new String[Scenes.ALL.length + 1];
        for (int i = 0; i < Scenes.ALL.length; i++) {
            ids[i] = Scenes.ALL[i].id();
        }
        ids[Scenes.ALL.length] = Scenes.IMAGES_ID;
        return ids;
    }

    private static <E extends Enum<E>> E cycle(E[] values, E current, int delta) {
        return values[mod(current.ordinal() + delta, values.length)];
    }

    /** Index of the first visible row so that the focused row is in view. */
    int firstVisible() {
        int n = options().size();
        return Math.max(0, Math.min(n - VISIBLE_ROWS, focus - VISIBLE_ROWS / 2));
    }

    /** {@code Math.floorMod} is API 24; the app supports API 23. */
    static int mod(int a, int n) {
        return ((a % n) + n) % n;
    }

    private static int indexOf(String[] a, String v) {
        for (int i = 0; i < a.length; i++) {
            if (a[i].equals(v)) {
                return i;
            }
        }
        return 0;
    }

    /** Draw the list on the left; the platform draws the live preview on the right. */
    public void draw(Painter p, float w, float h) {
        float mx = w * HomeRenderer.MARGIN_X;
        p.verticalGradient(0, 0, w, h, new int[] {0xFF131D2C, Colors.NIGHT}, new float[] {0f, 1f});
        p.text("Couchlab settings", mx, h * 0.14f, h * 0.05f, Colors.INK, true, Painter.ALIGN_LEFT);
        List<Option> opts = options();
        float y = h * 0.22f;
        float rowH = h * 0.064f;
        float listW = w * 0.44f;
        int first = firstVisible();
        int last = Math.min(opts.size(), first + VISIBLE_ROWS);
        for (int i = first; i < last; i++) {
            Option o = opts.get(i);
            boolean f = i == focus;
            float top = y + (i - first) * rowH;
            if (f) {
                p.roundRect(mx - h * 0.015f, top, mx + listW, top + rowH * 0.86f, h * 0.006f, 0x33E9F1F5);
                p.roundRect(mx - h * 0.015f, top, mx - h * 0.009f, top + rowH * 0.86f, h * 0.003f, Colors.LAMP);
            }
            float base = top + rowH * 0.58f;
            float size = h * 0.027f;
            p.text(o.label, mx + h * 0.01f, base, size, f ? Colors.INK : Colors.INK_MUTED, f, Painter.ALIGN_LEFT);
            if (!o.value.isEmpty()) {
                String v = f ? "‹  " + o.value + "  ›" : o.value;
                p.text(v, mx + listW - h * 0.02f, base, size, f ? Colors.LAMP : Colors.INK_MUTED, f, Painter.ALIGN_RIGHT);
            }
        }
        // Small triangles say there is more above or below (drawn, as the UI font has no arrow glyphs).
        float ax = mx + listW / 2;
        float a = h * 0.009f;
        if (first > 0) {
            float ay = y - h * 0.018f;
            p.polygon(new float[] {ax - a, ax + a, ax}, new float[] {ay + a, ay + a, ay}, 3, Colors.INK_MUTED,
                    Colors.INK_MUTED, ay, ay + a);
        }
        if (last < opts.size()) {
            float ay = y + VISIBLE_ROWS * rowH + h * 0.008f;
            p.polygon(new float[] {ax - a, ax + a, ax}, new float[] {ay, ay, ay + a}, 3, Colors.INK_MUTED,
                    Colors.INK_MUTED, ay, ay + a);
        }
        Option cur = opts.get(focus);
        float helpY = y + VISIBLE_ROWS * rowH + h * 0.07f;
        drawWrapped(p, cur.help, mx, helpY, listW, h * 0.026f, Colors.INK_MUTED);
    }

    /** Left, top, right, bottom of the live scene preview on the right half. */
    public static float[] previewRect(float w, float h) {
        float pw = w * 0.38f;
        float l = w * 0.55f;
        float t = h * 0.24f;
        return new float[] {l, t, l + pw, t + pw * 9f / 16f};
    }

    static void drawWrapped(Painter p, String text, float x, float y, float maxW, float size, int color) {
        String[] words = text.split(" ");
        StringBuilder line = new StringBuilder();
        float lineH = size * 1.45f;
        for (String word : words) {
            String candidate = line.length() == 0 ? word : line + " " + word;
            if (p.textWidth(candidate, size, false) > maxW && line.length() > 0) {
                p.text(line.toString(), x, y, size, color, false, Painter.ALIGN_LEFT);
                y += lineH;
                line = new StringBuilder(word);
            } else {
                line = new StringBuilder(candidate);
            }
        }
        if (line.length() > 0) {
            p.text(line.toString(), x, y, size, color, false, Painter.ALIGN_LEFT);
        }
    }
}
