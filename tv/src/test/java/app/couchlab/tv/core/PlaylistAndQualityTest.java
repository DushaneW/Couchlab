package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.HashSet;
import java.util.List;
import java.util.Set;

import org.junit.Test;

public class PlaylistAndQualityTest {
    private static final long MIN = 60_000L;

    @Test
    public void offShowsTheChosenScene() {
        AmbientSettings s = new AmbientSettings();
        s.sceneId = "strata";
        for (long t = 0; t < 100 * MIN; t += 7 * MIN) {
            assertEquals("strata", Playlist.sceneAt(s, t, 5));
        }
        assertEquals(-1, Playlist.untilNext(s, 0, 5));
    }

    @Test
    public void rotationVisitsEveryEntryOnWallClockSlots() {
        AmbientSettings s = new AmbientSettings();
        s.playlist = AmbientSettings.Playlist.SCENES_AND_IMAGES;
        s.rotateMinutes = 10;
        List<String> entries = Playlist.entries(s, 3);
        assertEquals(Scenes.ALL.length + 1, entries.size());
        Set<String> seen = new HashSet<>();
        for (int slot = 0; slot < entries.size(); slot++) {
            seen.add(Playlist.sceneAt(s, slot * 10 * MIN + 1, 3));
        }
        assertEquals("each entry once per cycle", entries.size(), seen.size());
        assertEquals("stable within a slot", Playlist.sceneAt(s, 0, 3), Playlist.sceneAt(s, 10 * MIN - 1, 3));
        assertEquals(4 * MIN, Playlist.untilNext(s, 6 * MIN, 3));
    }

    @Test
    public void imagesAreOnlyRotatedInWhenThereAreSome() {
        AmbientSettings s = new AmbientSettings();
        s.playlist = AmbientSettings.Playlist.SCENES_AND_IMAGES;
        assertFalse(Playlist.entries(s, 0).contains(Scenes.IMAGES_ID));
        s.playlist = AmbientSettings.Playlist.SCENES;
        assertFalse(Playlist.entries(s, 9).contains(Scenes.IMAGES_ID));
    }

    private static final long MS = 1_000_000L;

    @Test
    public void automaticQualityStepsDownWhenFramesAreSlow() {
        AmbientSettings s = new AmbientSettings();
        AdaptiveQuality q = new AdaptiveQuality();
        // Warm-up frames are ignored even if very slow.
        for (int i = 0; i < AdaptiveQuality.WARM_UP; i++) {
            assertFalse(q.record(s, 500 * MS, 33));
        }
        int switchedAt = -1;
        for (int i = 0; i < AdaptiveQuality.WINDOW; i++) {
            // 50 ms between frames for a 33 ms target: what the emulator's software GPU achieved.
            if (q.record(s, 50 * MS, 33)) {
                switchedAt = i;
            }
        }
        assertEquals("decides once a full window is seen", AdaptiveQuality.WINDOW - 1, switchedAt);
        assertTrue(s.degraded);
        assertTrue(s.lowPowerActive());
        assertFalse("one-way for the session", q.record(s, 1 * MS, 33));
    }

    @Test
    public void occasionalSlowFramesDoNotTriggerIt() {
        AmbientSettings s = new AmbientSettings();
        AdaptiveQuality q = new AdaptiveQuality();
        for (int i = 0; i < 400; i++) {
            // On time (one refresh late at worst), with one long stall in twenty: under the 90th percentile.
            q.record(s, (i % 20 == 0 ? 120 : (i % 3 == 0 ? 42 : 33)) * MS, 33);
        }
        assertFalse(s.degraded);
    }

    @Test
    public void onlyAutomaticModeAndMovingScenesAreWatched() {
        AmbientSettings full = new AmbientSettings();
        full.quality = AmbientSettings.Quality.FULL;
        AdaptiveQuality q = new AdaptiveQuality();
        for (int i = 0; i < 500; i++) {
            q.record(full, 100 * MS, 33);
        }
        assertFalse(full.degraded);
        AmbientSettings still = new AmbientSettings();
        AdaptiveQuality q2 = new AdaptiveQuality();
        for (int i = 0; i < 500; i++) {
            q2.record(still, 100 * MS, 0);
        }
        assertFalse("a still picture is drawn once a minute; its draw time is irrelevant", still.degraded);
    }
}
