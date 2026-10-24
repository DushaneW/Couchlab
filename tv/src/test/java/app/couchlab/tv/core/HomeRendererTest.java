package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;

import org.junit.Test;

public class HomeRendererTest {
    private static HomeModel model(int apps) {
        HomeModel m = new HomeModel();
        List<HomeModel.Tile> t = new ArrayList<>();
        for (int i = 0; i < apps; i++) {
            t.add(new HomeModel.Tile("org.example.a" + i, String.format("App %02d", i), HomeModel.Kind.APP));
        }
        m.setApps(t);
        m.setColumns(HomeRenderer.columnsFor(1920, 1080));
        return m;
    }

    @Test
    public void columnsFollowAspectRatio() {
        assertEquals(6, HomeRenderer.columnsFor(1920, 1080));
        assertEquals(6, HomeRenderer.columnsFor(3840, 2160));
        assertEquals(3, HomeRenderer.columnsFor(1080, 1920));
    }

    @Test
    public void tilesStayInsideTitleSafeArea() {
        float w = 1920;
        float h = 1080;
        int c = HomeRenderer.columnsFor(w, h);
        float right = w * HomeRenderer.MARGIN_X + c * HomeRenderer.tileWidth(w, h, c) + (c - 1) * HomeRenderer.gap(h);
        assertEquals(w * (1 - HomeRenderer.MARGIN_X), right, 0.5f);
        // Even fully focused, the outermost tile stays within the 5% safe margin.
        float grow = HomeRenderer.tileWidth(w, h, c) * HomeRenderer.FOCUS_SCALE / 2;
        assertTrue(right + grow < w * 0.95f);
    }

    @Test
    public void scrollingKeepsFocusedRowVisible() {
        HomeModel m = model(60);
        float w = 1920;
        float h = 1080;
        int c = HomeRenderer.columnsFor(w, h);
        float scroll = 0;
        while (m.grid.move(FocusGrid.Direction.DOWN)) {
            scroll = HomeRenderer.targetScroll(m, w, h, c, scroll);
            float top = HomeRenderer.rowTops(m.rows(), w, h, c)[m.grid.row()] - scroll;
            assertTrue("row top visible", top >= h * HomeRenderer.TOP - 1);
            assertTrue("row bottom visible", top + HomeRenderer.tileHeight(w, h, c) <= h * 0.95f);
        }
        while (m.grid.move(FocusGrid.Direction.UP)) {
            scroll = HomeRenderer.targetScroll(m, w, h, c, scroll);
        }
        assertEquals(0f, scroll, 0.01f);
    }

    @Test
    public void focusedTileIsLargerAndLabelledBrightly() {
        HomeModel m = model(4);
        RecordingPainter p = new RecordingPainter();
        HomeRenderer.Frame f = new HomeRenderer.Frame();
        f.time = "12:00";
        HomeRenderer.draw(p, 1920, 1080, m, f);
        assertEquals(0, p.depth);
        List<RecordingPainter.Op> clips = p.of("clip");
        float first = clips.get(1).v[2] - clips.get(1).v[0];
        float second = clips.get(2).v[2] - clips.get(2).v[0];
        assertTrue("focused tile grows", first > second * 1.05f);
        boolean litLabel = false;
        for (RecordingPainter.Op o : p.of("text")) {
            if ("App 00".equals(o.text) && o.color == Colors.INK) {
                litLabel = true;
            }
        }
        assertTrue(litLabel);
    }

    @Test
    public void emptyStateExplainsItself() {
        HomeModel m = model(0);
        RecordingPainter p = new RecordingPainter();
        HomeRenderer.draw(p, 1920, 1080, m, new HomeRenderer.Frame());
        boolean found = false;
        for (RecordingPainter.Op o : p.of("text")) {
            found |= o.text.startsWith("No apps found");
        }
        assertTrue(found);
    }

    @Test
    public void longLabelsAreEllipsised() {
        RecordingPainter p = new RecordingPainter();
        String s = HomeRenderer.fit(p, "A very long application name indeed", 100, 10, false);
        assertTrue(s.endsWith("…"));
        assertTrue(p.textWidth(s, 10, false) <= 100);
        assertEquals("Short", HomeRenderer.fit(p, "Short", 100, 10, false));
    }

    @Test
    public void paletteContrastIsReadableFromTheSofa() {
        // WCAG AA for text on the darkest background the UI uses.
        assertTrue(Colors.contrast(Colors.INK, Colors.NIGHT) >= 7);
        assertTrue(Colors.contrast(Colors.INK_MUTED, Colors.NIGHT) >= 4.5);
        assertTrue(Colors.contrast(Colors.LAMP, Colors.NIGHT) >= 3);
    }
}
