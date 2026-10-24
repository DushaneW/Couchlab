package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.HashMap;
import java.util.Map;

import org.junit.Test;

public class AmbientSettingsTest {
    @Test
    public void roundTrip() {
        AmbientSettings s = new AmbientSettings();
        s.sceneId = "embers";
        s.motion = AmbientSettings.Motion.NORMAL;
        s.brightness = 0.6f;
        s.clock = false;
        s.clockSize = AmbientSettings.ClockSize.LARGE;
        s.clockPosition = AmbientSettings.ClockPosition.TOP_RIGHT;
        s.clockScrim = true;
        s.quality = AmbientSettings.Quality.LOW_POWER;
        s.playlist = AmbientSettings.Playlist.SCENES_AND_IMAGES;
        s.rotateMinutes = 30;
        s.parallax = true;
        s.degraded = true;
        AmbientSettings back = AmbientSettings.fromMap(Codec.decodeMap(Codec.encodeMap(s.toMap())));
        assertEquals("embers", back.sceneId);
        assertEquals(AmbientSettings.Motion.NORMAL, back.motion);
        assertEquals(0.6f, back.brightness, 1e-6);
        assertFalse(back.clock);
        assertEquals(AmbientSettings.ClockSize.LARGE, back.clockSize);
        assertEquals(AmbientSettings.ClockPosition.TOP_RIGHT, back.clockPosition);
        assertTrue(back.clockScrim);
        assertEquals(AmbientSettings.Quality.LOW_POWER, back.quality);
        assertEquals(AmbientSettings.Playlist.SCENES_AND_IMAGES, back.playlist);
        assertEquals(30, back.rotateMinutes);
        assertTrue(back.parallax);
        assertFalse("the automatic downgrade is never stored", back.degraded);
    }

    @Test
    public void corruptValuesFallBackToDefaults() {
        Map<String, String> m = new HashMap<>();
        m.put("scene", "../../evil");
        m.put("motion", "WARP");
        m.put("brightness", "NaN");
        m.put("clock_size", "HUGE");
        m.put("quality", "ULTRA");
        m.put("playlist", "");
        m.put("rotate_minutes", "1");
        AmbientSettings s = AmbientSettings.fromMap(m);
        assertEquals(Scenes.DEFAULT_ID, s.sceneId);
        assertEquals(AmbientSettings.Motion.GENTLE, s.motion);
        assertEquals(0.8f, s.brightness, 1e-6);
        assertEquals(AmbientSettings.ClockSize.MEDIUM, s.clockSize);
        assertEquals(AmbientSettings.Quality.AUTO, s.quality);
        assertEquals(AmbientSettings.Playlist.OFF, s.playlist);
        assertEquals("only offered intervals", 10, s.rotateMinutes);
        m.put("brightness", "7");
        assertEquals("clamped", 1f, AmbientSettings.fromMap(m).brightness, 1e-6);
        m.put("brightness", "0.01");
        assertEquals("never fully black", 0.4f, AmbientSettings.fromMap(m).brightness, 1e-6);
    }

    @Test
    public void settingsFrom020KeepTheirLowPowerChoice() {
        Map<String, String> m = new HashMap<>();
        m.put("low_power", "true");
        assertEquals(AmbientSettings.Quality.LOW_POWER, AmbientSettings.fromMap(m).quality);
        m.put("low_power", "false");
        assertEquals(AmbientSettings.Quality.AUTO, AmbientSettings.fromMap(m).quality);
    }

    @Test
    public void lowPowerCapsFrameRate() {
        AmbientSettings s = new AmbientSettings();
        s.motion = AmbientSettings.Motion.NORMAL;
        assertEquals(33, s.effectiveFrameIntervalMs());
        s.quality = AmbientSettings.Quality.LOW_POWER;
        assertEquals(66, s.effectiveFrameIntervalMs());
        assertEquals(0.5f, s.renderScale(), 0);
        s.motion = AmbientSettings.Motion.OFF;
        assertEquals("still pictures are drawn once", 0, s.effectiveFrameIntervalMs());
    }

    @Test
    public void automaticQualityFollowsTheDowngradeOnlyInAuto() {
        AmbientSettings s = new AmbientSettings();
        s.degraded = true;
        assertTrue(s.lowPowerActive());
        s.quality = AmbientSettings.Quality.FULL;
        assertFalse("Full ignores the automatic downgrade", s.lowPowerActive());
    }
}
