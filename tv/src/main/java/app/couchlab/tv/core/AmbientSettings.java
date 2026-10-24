package app.couchlab.tv.core;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * User preferences for the ambient engine and home screen. Stored as plain
 * key/value strings; unknown or corrupt values fall back to defaults instead
 * of crashing the launcher.
 */
public final class AmbientSettings {
    public enum Motion {
        OFF("Still", 0f, 0),
        GENTLE("Gentle", 0.5f, 66),
        NORMAL("Normal", 1f, 33);

        public final String label;
        /** Multiplier applied to scene time. */
        public final float speed;
        /** Target frame interval; 0 means draw once. */
        public final int frameIntervalMs;

        Motion(String label, float speed, int frameIntervalMs) {
            this.label = label;
            this.speed = speed;
            this.frameIntervalMs = frameIntervalMs;
        }
    }

    /** Which scenes the screensaver rotates through. */
    public enum Playlist {
        OFF("Off"),
        SCENES("All scenes"),
        SCENES_AND_IMAGES("Scenes and your images");

        public final String label;

        Playlist(String label) {
            this.label = label;
        }
    }

    public enum ClockSize {
        SMALL("Small", 0.06f),
        MEDIUM("Medium", 0.085f),
        LARGE("Large", 0.12f);

        public final String label;
        /** Height of the digits as a fraction of the screen height. */
        public final float height;

        ClockSize(String label, float height) {
            this.label = label;
            this.height = height;
        }
    }

    public enum ClockPosition {
        BOTTOM_LEFT("Bottom left"),
        BOTTOM_RIGHT("Bottom right"),
        TOP_RIGHT("Top right"),
        CENTER("Centre");

        public final String label;

        ClockPosition(String label) {
            this.label = label;
        }
    }

    public enum Quality {
        /** Full quality until frames take too long, then low power for the rest of the session. */
        AUTO("Automatic"),
        FULL("Full"),
        LOW_POWER("Low power");

        public final String label;

        Quality(String label) {
            this.label = label;
        }
    }

    public static final float[] BRIGHTNESS_STEPS = {1.0f, 0.8f, 0.6f, 0.4f};
    public static final int[] ROTATE_MINUTES = {5, 10, 30, 60};

    public String sceneId = Scenes.DEFAULT_ID;
    public Motion motion = Motion.GENTLE;
    /** Maximum brightness of the ambient picture, 0.4–1.0. */
    public float brightness = 0.8f;
    public boolean clock = true;
    public ClockSize clockSize = ClockSize.MEDIUM;
    public ClockPosition clockPosition = ClockPosition.BOTTOM_LEFT;
    /** A soft dark backdrop behind the clock for bright images. */
    public boolean clockScrim = false;
    public Quality quality = Quality.AUTO;
    public Playlist playlist = Playlist.OFF;
    public int rotateMinutes = 10;
    /** Slow depth movement on scenes that have real layers. */
    public boolean parallax = false;

    /**
     * Set at run time by {@link AdaptiveQuality} when {@link Quality#AUTO}
     * found the TV too slow. Never stored, so each session starts at full quality.
     */
    public boolean degraded;

    /** Whether half-resolution, reduced frame-rate rendering is in effect now. */
    public boolean lowPowerActive() {
        return quality == Quality.LOW_POWER || (quality == Quality.AUTO && degraded);
    }

    public Map<String, String> toMap() {
        Map<String, String> m = new LinkedHashMap<>();
        m.put("scene", sceneId);
        m.put("motion", motion.name());
        m.put("brightness", Float.toString(brightness));
        m.put("clock", Boolean.toString(clock));
        m.put("clock_size", clockSize.name());
        m.put("clock_position", clockPosition.name());
        m.put("clock_scrim", Boolean.toString(clockScrim));
        m.put("quality", quality.name());
        m.put("playlist", playlist.name());
        m.put("rotate_minutes", Integer.toString(rotateMinutes));
        m.put("parallax", Boolean.toString(parallax));
        return m;
    }

    private static <E extends Enum<E>> E parseEnum(Class<E> type, String value, E fallback) {
        if (value != null) {
            for (E e : type.getEnumConstants()) {
                if (e.name().equals(value)) {
                    return e;
                }
            }
        }
        return fallback;
    }

    public static AmbientSettings fromMap(Map<String, String> m) {
        AmbientSettings s = new AmbientSettings();
        String scene = m.get("scene");
        if (scene != null && Scenes.isKnown(scene)) {
            s.sceneId = scene;
        }
        s.motion = parseEnum(Motion.class, m.get("motion"), s.motion);
        String b = m.get("brightness");
        if (b != null) {
            try {
                float v = Float.parseFloat(b);
                if (!Float.isNaN(v)) {
                    s.brightness = Math.max(0.4f, Math.min(1f, v));
                }
            } catch (NumberFormatException ignored) {
                // Keep the default; a corrupt value must not break the screensaver.
            }
        }
        s.clock = !"false".equals(m.get("clock"));
        s.clockSize = parseEnum(ClockSize.class, m.get("clock_size"), s.clockSize);
        s.clockPosition = parseEnum(ClockPosition.class, m.get("clock_position"), s.clockPosition);
        s.clockScrim = "true".equals(m.get("clock_scrim"));
        // Settings from 0.2.0 stored only a low-power switch.
        Quality legacy = "true".equals(m.get("low_power")) ? Quality.LOW_POWER : Quality.AUTO;
        s.quality = parseEnum(Quality.class, m.get("quality"), legacy);
        s.playlist = parseEnum(Playlist.class, m.get("playlist"), s.playlist);
        String r = m.get("rotate_minutes");
        if (r != null) {
            for (int allowed : ROTATE_MINUTES) {
                if (Integer.toString(allowed).equals(r)) {
                    s.rotateMinutes = allowed;
                }
            }
        }
        s.parallax = "true".equals(m.get("parallax"));
        return s;
    }

    /** Frame interval actually used, accounting for low-power mode. */
    public int effectiveFrameIntervalMs() {
        if (motion.frameIntervalMs == 0) {
            return 0;
        }
        return lowPowerActive() ? Math.max(66, motion.frameIntervalMs) : motion.frameIntervalMs;
    }

    /** Fraction of the view size the scene is rendered at. */
    public float renderScale() {
        return lowPowerActive() ? 0.5f : 1f;
    }
}
