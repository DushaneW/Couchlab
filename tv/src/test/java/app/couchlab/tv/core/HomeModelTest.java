package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import org.junit.Test;

public class HomeModelTest {
    private static List<HomeModel.Tile> apps(int n) {
        List<HomeModel.Tile> out = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            out.add(new HomeModel.Tile("org.example.app" + (char) ('a' + i), "App " + (char) ('A' + i), HomeModel.Kind.APP));
        }
        Collections.reverse(out);
        return out;
    }

    private static List<String> sections(HomeModel m) {
        List<String> s = new ArrayList<>();
        for (HomeModel.Row r : m.rows()) {
            s.add(r.section + ":" + r.tiles.size());
        }
        return s;
    }

    @Test
    public void rowsAreBuiltInOrderAndAppsSorted() {
        HomeModel m = new HomeModel();
        m.setColumns(4);
        m.setApps(apps(9));
        m.setPinned(Arrays.asList("org.example.appc", "org.example.missing"));
        m.setRecent(Arrays.asList("org.example.appc", "org.example.appe"));
        assertEquals(Arrays.asList("pinned:1", "recent:1", "apps:4", "apps:4", "apps:1", "couchlab:3"), sections(m));
        assertEquals("App A", m.rows().get(2).tiles.get(0).label);
        assertEquals("missing pinned apps stay stored", 2, m.pinnedIds().size());
    }

    @Test
    public void emptyCatalogStillOffersCouchlabTiles() {
        HomeModel m = new HomeModel();
        m.setApps(new ArrayList<HomeModel.Tile>());
        assertEquals(Arrays.asList("apps:0", "couchlab:3"), sections(m));
        assertEquals(HomeModel.Kind.AMBIENT, m.focused().kind);
    }

    @Test
    public void longPressPinsAndRespectsLimit() {
        HomeModel m = new HomeModel();
        m.setApps(apps(12));
        String msg = m.longPress();
        assertTrue(msg, msg.startsWith("Pinned App A"));
        assertEquals("pinned", m.focusedRow().section);
        List<String> many = new ArrayList<>();
        for (int i = 0; i < HomeModel.MAX_PINNED; i++) {
            many.add("org.example.app" + (char) ('a' + i));
        }
        m.setPinned(many);
        m.grid.focus(m.rows().size() - 2, 5); // App L, not pinned
        assertTrue(m.longPress().contains("up to"));
    }

    @Test
    public void moveModeReordersAndUnpins() {
        HomeModel m = new HomeModel();
        m.setApps(apps(5));
        m.setPinned(Arrays.asList("org.example.appa", "org.example.appb", "org.example.appc"));
        m.grid.focus(0, 0);
        assertTrue(m.longPress().startsWith("Moving"));
        assertEquals(HomeModel.Mode.MOVE, m.mode());
        m.moveModeKey(FocusGrid.Direction.RIGHT);
        m.moveModeKey(FocusGrid.Direction.RIGHT);
        assertEquals(Arrays.asList("org.example.appb", "org.example.appc", "org.example.appa"), m.pinnedIds());
        assertEquals("focus follows the moved tile", "org.example.appa", m.focused().id);
        m.moveModeKey(FocusGrid.Direction.DOWN);
        assertEquals(HomeModel.Mode.NORMAL, m.mode());
        assertEquals(Arrays.asList("org.example.appb", "org.example.appc"), m.pinnedIds());
    }

    @Test
    public void utilityTilesCannotBePinned() {
        HomeModel m = new HomeModel();
        m.setApps(apps(2));
        m.grid.focus(m.rows().size() - 1, 0);
        assertNull(m.longPress());
    }

    @Test
    public void focusSurvivesCatalogRefresh() {
        HomeModel m = new HomeModel();
        m.setColumns(3);
        m.setApps(apps(7));
        m.grid.focus(1, 1);
        String id = m.focused().id;
        List<HomeModel.Tile> more = apps(7);
        more.add(new HomeModel.Tile("org.example.aaa", "AAA", HomeModel.Kind.APP));
        m.setApps(more);
        assertEquals(id, m.focused().id);
    }

    @Test
    public void recentIsCappedAndForgettable() {
        HomeModel m = new HomeModel();
        m.setApps(apps(10));
        for (int i = 0; i < 9; i++) {
            m.recordLaunch("org.example.app" + (char) ('a' + i));
        }
        assertEquals(HomeModel.MAX_RECENT, m.recentIds().size());
        assertEquals("org.example.appi", m.recentIds().get(0));
        m.forget("org.example.appi");
        assertEquals("org.example.apph", m.recentIds().get(0));
    }
}
