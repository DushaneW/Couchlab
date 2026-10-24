package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class SettingsModelTest {
    @Test
    public void sceneCyclesThroughAllIncludingImages() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 0);
        int n = Scenes.ALL.length + 1;
        String start = m.ambient.sceneId;
        boolean sawImages = false;
        for (int i = 0; i < n; i++) {
            assertEquals(SettingsModel.Id.SCENE, m.change(1));
            sawImages |= Scenes.IMAGES_ID.equals(m.ambient.sceneId);
        }
        assertTrue(sawImages);
        assertEquals(start, m.ambient.sceneId);
        m.change(-1);
        assertEquals(Scenes.IMAGES_ID, m.ambient.sceneId);
        assertTrue(m.options().get(0).help.startsWith("No images yet"));
    }

    @Test
    public void focusIsBoundedAndTogglesWork() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 3);
        assertFalse(m.moveFocus(-1));
        while (m.moveFocus(1)) {
            // to the end
        }
        assertEquals(SettingsModel.Id.PREVIEW, m.options().get(m.focus()).id);
        assertNull("Left on an action does nothing", m.change(-1));
        m.moveFocus(-1);
        assertEquals(SettingsModel.Id.HOME, m.change(1));
        assertTrue(m.homeOffered);
    }

    private static void focusOn(SettingsModel m, SettingsModel.Id id) {
        while (m.moveFocus(-1)) {
            // to the top
        }
        while (m.options().get(m.focus()).id != id) {
            assertTrue("option " + id + " exists", m.moveFocus(1));
        }
    }

    @Test
    public void newOptionsCycleAndExplainThemselves() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 0);
        focusOn(m, SettingsModel.Id.CLOCK_SIZE);
        m.change(1);
        assertEquals(AmbientSettings.ClockSize.LARGE, m.ambient.clockSize);
        focusOn(m, SettingsModel.Id.ROTATE);
        m.change(1);
        assertEquals(30, m.ambient.rotateMinutes);
        focusOn(m, SettingsModel.Id.QUALITY);
        m.ambient.degraded = true;
        assertTrue(m.options().get(m.focus()).help.contains("switched to low power"));
        m.change(1);
        assertEquals(AmbientSettings.Quality.FULL, m.ambient.quality);
        assertFalse("choosing a quality clears the automatic downgrade", m.ambient.degraded);
        focusOn(m, SettingsModel.Id.PLAYLIST);
        m.change(-1);
        assertEquals(AmbientSettings.Playlist.SCENES_AND_IMAGES, m.ambient.playlist);
        assertTrue(m.options().get(m.focus()).help.startsWith("No images yet"));
    }

    @Test
    public void parallaxIsOnlyOfferedForLayeredScenes() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 0);
        focusOn(m, SettingsModel.Id.PARALLAX);
        assertEquals(SettingsModel.Id.PARALLAX, m.change(1));
        assertTrue(m.ambient.parallax);
        m.ambient.sceneId = "embers";
        assertEquals("Not for this scene", m.options().get(m.focus()).value);
        assertNull(m.change(1));
        assertTrue("unchanged", m.ambient.parallax);
    }

    @Test
    public void longListScrollsToKeepFocusVisible() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 0);
        int n = m.options().size();
        assertTrue(n > SettingsModel.VISIBLE_ROWS);
        for (int i = 0; i < n; i++) {
            int first = m.firstVisible();
            assertTrue(m.focus() >= first && m.focus() < first + SettingsModel.VISIBLE_ROWS);
            m.moveFocus(1);
        }
        RecordingPainter p = new RecordingPainter();
        m.draw(p, 1920, 1080);
        for (RecordingPainter.Op o : p.of("text")) {
            assertTrue("text stays on screen: " + o.text, o.v[1] <= 1080 * 0.95f);
        }
    }

    @Test
    public void brightnessSteps() {
        SettingsModel m = new SettingsModel(new AmbientSettings(), false, 0);
        focusOn(m, SettingsModel.Id.BRIGHTNESS);
        m.ambient.brightness = 1f;
        m.change(1);
        assertEquals(0.8f, m.ambient.brightness, 1e-6);
        m.change(-2);
        assertEquals(0.4f, m.ambient.brightness, 1e-6);
    }

    @Test
    public void floorMod() {
        assertEquals(4, SettingsModel.mod(-1, 5));
        assertEquals(0, SettingsModel.mod(5, 5));
    }
}
