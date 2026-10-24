package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;

import org.junit.Test;

public class RenderingTest {
    private static final int[][] SIZES = {{1920, 1080}, {3840, 2160}, {1280, 720}};

    private static RecordingPainter draw(Scenes.Scene s, float w, float h, double t) {
        RecordingPainter p = new RecordingPainter();
        s.draw(p, w, h, t);
        assertEquals("save/restore balanced", 0, p.depth);
        return p;
    }

    @Test
    public void everySceneRendersWithinBudgetAtTvResolutions() {
        for (Scenes.Scene s : Scenes.ALL) {
            for (int[] size : SIZES) {
                for (double t : new double[] {0, 1800, 86400 * 3}) {
                    RecordingPainter p = draw(s, size[0], size[1], t);
                    assertTrue(s.id() + " draws something", p.ops.size() > 0);
                    // Bound the per-frame work so weak TV GPUs are not overloaded.
                    assertTrue(s.id() + " op count " + p.ops.size(), p.ops.size() <= 2 * Scenes.Embers.COUNT + 10);
                }
            }
        }
    }

    @Test
    public void scenesAreDeterministicAndAnimated() {
        for (Scenes.Scene s : Scenes.ALL) {
            String a = signature(draw(s, 1920, 1080, 100));
            assertEquals(s.id() + " deterministic", a, signature(draw(s, 1920, 1080, 100)));
            if (!s.id().equals("plain")) {
                assertNotEquals(s.id() + " moves over time", a, signature(draw(s, 1920, 1080, 160)));
            }
        }
    }

    @Test
    public void resolutionIndependentLayout() {
        // The same scene at 4K is the 1080p scene scaled by two.
        RecordingPainter hd = draw(Scenes.byId("low_tide"), 1920, 1080, 500);
        RecordingPainter uhd = draw(Scenes.byId("low_tide"), 3840, 2160, 500);
        List<RecordingPainter.Op> a = hd.of("polygon");
        List<RecordingPainter.Op> b = uhd.of("polygon");
        assertEquals(a.size(), b.size());
        for (int i = 0; i < a.size(); i++) {
            for (int k = 0; k < a.get(i).v.length; k++) {
                assertEquals(a.get(i).v[k] * 2, b.get(i).v[k], 0.5f);
            }
        }
    }

    @Test
    public void ridgesStayAboveWater() {
        RecordingPainter p = draw(Scenes.byId("low_tide"), 1920, 1080, 1234);
        for (RecordingPainter.Op o : p.of("polygon")) {
            for (int i = 1; i < o.v.length - 2; i += 2) {
                assertTrue(o.v[i] <= 1080 * 0.80f + 0.01f);
                assertTrue(o.v[i] >= 0);
            }
        }
    }

    private static String signature(RecordingPainter p) {
        StringBuilder b = new StringBuilder();
        for (RecordingPainter.Op o : p.ops) {
            b.append(o.kind);
            for (float f : o.v) {
                b.append(',').append(Math.round(f * 10));
            }
        }
        return b.toString();
    }

    @Test
    public void overlayDriftIsBoundedAndChangesEveryFiveMinutes() {
        List<String> seen = new ArrayList<>();
        for (int slot = 0; slot < 50; slot++) {
            float[] d = AmbientOverlay.drift(slot * 5 * 60_000L);
            assertTrue(Math.abs(d[0]) <= 0.03f && Math.abs(d[1]) <= 0.025f);
            assertEquals("stable within a slot", d[0], AmbientOverlay.drift(slot * 5 * 60_000L + 299_000)[0], 0);
            seen.add(d[0] + "/" + d[1]);
        }
        assertTrue("positions vary", new java.util.HashSet<>(seen).size() > 40);
    }

    @Test
    public void dimmingMatchesBrightnessCap() {
        RecordingPainter p = new RecordingPainter();
        AmbientOverlay.dim(p, 100, 100, 0.6f);
        assertEquals(1, p.ops.size());
        assertEquals(Math.round(0.4f * 255), Colors.alpha(p.ops.get(0).color));
        RecordingPainter full = new RecordingPainter();
        AmbientOverlay.dim(full, 100, 100, 1f);
        assertEquals(0, full.ops.size());
    }

    @Test
    public void parallaxOffIsTheOriginalPictureAndOnMovesNearLayersMore() {
        Scenes.Scene tide = Scenes.byId("low_tide");
        RecordingPainter plain = draw(tide, 1920, 1080, 777);
        RecordingPainter zero = new RecordingPainter();
        ((Scenes.Layered) tide).draw(zero, 1920, 1080, 777, 0f);
        assertEquals("parallax 0 is identical", signature(plain), signature(zero));

        // At t = 0 the camera is centred horizontally and high vertically, so ridges only rise.
        double t1 = 0;
        RecordingPainter a = new RecordingPainter();
        RecordingPainter b = new RecordingPainter();
        ((Scenes.Layered) tide).draw(a, 1920, 1080, t1, 1f);
        ((Scenes.Layered) tide).draw(b, 1920, 1080, t1, 0f);
        List<RecordingPainter.Op> pa = a.of("polygon");
        List<RecordingPainter.Op> pb = b.of("polygon");
        float previous = -1;
        for (int layer = 0; layer < pa.size(); layer++) {
            float shift = Math.abs(meanY(pa.get(layer)) - meanY(pb.get(layer)));
            assertTrue("layer " + layer + " shifts no less than the layer behind it", shift >= previous - 0.01f);
            previous = shift;
        }
        assertTrue("the nearest ridge visibly moves", previous > 1f);
        for (RecordingPainter.Op o : pa) {
            for (int i = 1; i < o.v.length - 2; i += 2) {
                assertTrue("ridges stay above the water with parallax", o.v[i] <= 1080 * 0.80f + 0.01f);
            }
        }
        assertTrue(Scenes.supportsParallax("low_tide"));
        assertTrue(!Scenes.supportsParallax("embers") && !Scenes.supportsParallax(Scenes.IMAGES_ID));
    }

    private static float meanY(RecordingPainter.Op polygon) {
        float sum = 0;
        int n = 0;
        // Skip the two closing points at the waterline and the gradient bounds.
        for (int i = 1; i < polygon.v.length - 6; i += 2) {
            sum += polygon.v[i];
            n++;
        }
        return sum / n;
    }

    @Test
    public void everyClockLayoutStaysInsideTheTitleSafeArea() {
        for (AmbientSettings.ClockSize size : AmbientSettings.ClockSize.values()) {
            for (AmbientSettings.ClockPosition pos : AmbientSettings.ClockPosition.values()) {
                for (long slot = 0; slot < 30; slot++) {
                    AmbientSettings s = new AmbientSettings();
                    s.clockSize = size;
                    s.clockPosition = pos;
                    s.clockScrim = true;
                    s.brightness = 1f;
                    RecordingPainter p = new RecordingPainter();
                    AmbientOverlay.draw(p, 1920, 1080, slot * 5 * 60_000L, "21:40", "Friday 23 October", s);
                    assertEquals("scrim drawn", 1, p.of("radial").size());
                    for (RecordingPainter.Op t : p.of("text")) {
                        float x = t.v[0];
                        float baseline = t.v[1];
                        float textSize = t.v[2];
                        float width = p.textWidth(t.text, textSize, true);
                        float left = pos == AmbientSettings.ClockPosition.BOTTOM_LEFT ? x
                                : pos == AmbientSettings.ClockPosition.CENTER ? x - width / 2 : x - width;
                        String where = size + "/" + pos + "/" + slot + " " + t.text;
                        assertTrue(where + " left", left >= 1920 * 0.035f);
                        assertTrue(where + " right", left + width <= 1920 * 0.965f);
                        assertTrue(where + " top", baseline - textSize >= 1080 * 0.035f);
                        assertTrue(where + " bottom", baseline <= 1080 * 0.95f);
                    }
                }
            }
        }
    }

    @Test
    public void clockIsHiddenWhenDisabled() {
        AmbientSettings s = new AmbientSettings();
        s.clock = false;
        RecordingPainter p = new RecordingPainter();
        AmbientOverlay.draw(p, 1920, 1080, 0, "21:40", "Friday", s);
        assertEquals(0, p.of("text").size());
    }
}
