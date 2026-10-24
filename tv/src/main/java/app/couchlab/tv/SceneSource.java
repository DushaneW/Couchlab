package app.couchlab.tv;

import android.content.Context;
import android.graphics.Bitmap;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;

import java.io.File;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import app.couchlab.tv.core.AmbientSettings;
import app.couchlab.tv.core.Painter;
import app.couchlab.tv.core.Playlist;
import app.couchlab.tv.core.Scenes;

/**
 * Draws the selected scene, or the playlist's current one. For "Your images"
 * it owns at most two decoded bitmaps (current and the one fading out),
 * decoded off the main thread at screen size, and rotates to the next image
 * every ten minutes.
 */
final class SceneSource {
    static final long ROTATE_MS = 10 * 60_000L;
    static final long FADE_MS = 4_000L;
    /** Scene time used when motion is off, and as the starting point otherwise. */
    static final double T0 = 1800.0;

    interface Invalidator {
        void invalidateScene();
    }

    private final Context context;
    private final Invalidator invalidator;
    private final ExecutorService decoder = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    AmbientSettings settings;
    /** The screensaver follows the playlist; the settings preview shows the chosen scene. */
    boolean followPlaylist = true;

    private List<File> files;
    private int index = -1;
    private Bitmap current;
    private Bitmap previous;
    private long switchedAt;
    private boolean decoding;
    private int targetW;
    private int targetH;

    SceneSource(Context context, AmbientSettings settings, Invalidator invalidator) {
        this.context = context;
        this.settings = settings;
        this.invalidator = invalidator;
    }

    /** The scene showing now: the playlist's entry for this time slot, or the chosen scene. */
    String activeSceneId() {
        if (!followPlaylist || settings.playlist == AmbientSettings.Playlist.OFF) {
            return settings.sceneId;
        }
        if (files == null) {
            files = Wallpapers.list(context);
        }
        return Playlist.sceneAt(settings, System.currentTimeMillis(), files.size());
    }

    boolean usesImages() {
        return Scenes.IMAGES_ID.equals(activeSceneId());
    }

    /** Whether "Your images" is selected but nothing could be shown yet. */
    boolean imagesMissing() {
        return usesImages() && current == null && !decoding;
    }

    void draw(Painter p, float w, float h, double t) {
        if (usesImages()) {
            ensureImage((int) w, (int) h);
            if (current != null) {
                long now = SystemClock.uptimeMillis();
                float fade = Math.min(1f, (now - switchedAt) / (float) FADE_MS);
                p.rect(0, 0, w, h, 0xFF000000);
                if (previous != null && fade < 1f) {
                    Scenes.drawImage(p, previous, previous.getWidth(), previous.getHeight(), w, h, t, 255);
                }
                Scenes.drawImage(p, current, current.getWidth(), current.getHeight(), w, h, t, Math.round(255 * fade));
                if (fade < 1f) {
                    invalidator.invalidateScene();
                } else if (previous != null) {
                    previous.recycle();
                    previous = null;
                }
                return;
            }
        }
        Scenes.Scene s = Scenes.byId(activeSceneId());
        Scenes.draw(s != null ? s : Scenes.byId(Scenes.DEFAULT_ID), p, w, h, t, settings.parallax);
    }

    private void ensureImage(int w, int h) {
        long now = SystemClock.uptimeMillis();
        boolean due = current == null || now - switchedAt > ROTATE_MS || w != targetW || h != targetH;
        if (!due || decoding) {
            return;
        }
        if (files == null) {
            files = Wallpapers.list(context);
        }
        if (files.isEmpty()) {
            return;
        }
        decoding = true;
        targetW = w;
        targetH = h;
        final int next = (index + 1) % files.size();
        final File file = files.get(next);
        decoder.execute(new Runnable() {
            @Override
            public void run() {
                final Bitmap bm = Wallpapers.decode(file, Math.max(1, targetW), Math.max(1, targetH));
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        decoding = false;
                        index = next;
                        if (bm == null) {
                            // Skip unreadable files; try the next one on the next frame.
                            files.remove(file);
                            index = Math.max(-1, index - 1);
                        } else {
                            if (previous != null) {
                                previous.recycle();
                            }
                            previous = current;
                            current = bm;
                            switchedAt = SystemClock.uptimeMillis();
                        }
                        invalidator.invalidateScene();
                    }
                });
            }
        });
    }

    /** Re-read the image folder (after settings change). */
    void reload() {
        files = null;
        release();
    }

    void release() {
        if (current != null) {
            current.recycle();
            current = null;
        }
        if (previous != null) {
            previous.recycle();
            previous = null;
        }
        index = -1;
    }

    void shutdown() {
        decoder.shutdownNow();
        release();
    }
}
