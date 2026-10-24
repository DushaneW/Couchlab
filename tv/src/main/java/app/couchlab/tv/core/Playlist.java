package app.couchlab.tv.core;

import java.util.ArrayList;
import java.util.List;

/**
 * Which scene is showing at a given moment. Rotation follows wall-clock
 * slots, so restarting the screensaver continues the same sequence instead
 * of always beginning with the first scene.
 */
public final class Playlist {
    private Playlist() {}

    /** Scenes in the rotation; "Your images" counts as one entry when it has images. */
    public static List<String> entries(AmbientSettings s, int imageCount) {
        List<String> out = new ArrayList<>();
        if (s.playlist == AmbientSettings.Playlist.OFF) {
            out.add(s.sceneId);
            return out;
        }
        for (Scenes.Scene scene : Scenes.ALL) {
            out.add(scene.id());
        }
        if (s.playlist == AmbientSettings.Playlist.SCENES_AND_IMAGES && imageCount > 0) {
            out.add(Scenes.IMAGES_ID);
        }
        return out;
    }

    public static String sceneAt(AmbientSettings s, long epochMillis, int imageCount) {
        List<String> e = entries(s, imageCount);
        long slot = Math.max(0, epochMillis) / (s.rotateMinutes * 60_000L);
        return e.get((int) (slot % e.size()));
    }

    /** Milliseconds until the next scene change, or -1 when not rotating. */
    public static long untilNext(AmbientSettings s, long epochMillis, int imageCount) {
        if (entries(s, imageCount).size() < 2) {
            return -1;
        }
        long len = s.rotateMinutes * 60_000L;
        return len - Math.max(0, epochMillis) % len;
    }
}
