package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class FocusGridTest {
    private static FocusGrid grid(int... rows) {
        FocusGrid g = new FocusGrid();
        g.setRows(rows);
        return g;
    }

    @Test
    public void startsAtFirstTileAndStopsAtEdges() {
        FocusGrid g = grid(3, 2);
        assertEquals(0, g.row());
        assertEquals(0, g.column());
        assertFalse(g.move(FocusGrid.Direction.LEFT));
        assertFalse(g.move(FocusGrid.Direction.UP));
        assertTrue(g.move(FocusGrid.Direction.RIGHT));
        assertTrue(g.move(FocusGrid.Direction.RIGHT));
        assertFalse("never wraps", g.move(FocusGrid.Direction.RIGHT));
        assertEquals(2, g.column());
    }

    @Test
    public void downClampsToShorterRowAndUpReturnsToRememberedColumn() {
        FocusGrid g = grid(6, 2);
        g.focus(0, 5);
        assertTrue(g.move(FocusGrid.Direction.DOWN));
        assertEquals(1, g.row());
        assertEquals(1, g.column());
        assertTrue(g.move(FocusGrid.Direction.UP));
        assertEquals(5, g.column());
    }

    @Test
    public void unvisitedRowKeepsCurrentColumn() {
        FocusGrid g = grid(6, 6, 6);
        g.focus(0, 3);
        g.move(FocusGrid.Direction.DOWN);
        assertEquals(3, g.column());
        g.move(FocusGrid.Direction.LEFT);
        g.move(FocusGrid.Direction.DOWN);
        assertEquals(2, g.column());
        g.move(FocusGrid.Direction.UP);
        assertEquals("row 1 remembers column 2", 2, g.column());
    }

    @Test
    public void emptyRowsAreSkipped() {
        FocusGrid g = grid(2, 0, 0, 4);
        assertTrue(g.move(FocusGrid.Direction.DOWN));
        assertEquals(3, g.row());
        assertTrue(g.move(FocusGrid.Direction.UP));
        assertEquals(0, g.row());
    }

    @Test
    public void allEmptyMeansNoFocus() {
        FocusGrid g = grid(0, 0);
        assertTrue(g.isEmpty());
        assertFalse(g.move(FocusGrid.Direction.DOWN));
    }

    @Test
    public void shrinkingRowsKeepsFocusValid() {
        FocusGrid g = grid(5, 5, 5);
        g.focus(2, 4);
        g.setRows(new int[] {5, 2});
        assertEquals("nearest remaining row", 1, g.row());
        assertEquals(1, g.column());
        g.focus(1, 1);
        g.setRows(new int[] {5, 0});
        assertEquals(0, g.row());
    }

    @Test
    public void resetGoesHome() {
        FocusGrid g = grid(3, 3);
        g.focus(1, 2);
        g.reset();
        assertEquals(0, g.row());
        assertEquals(0, g.column());
    }
}
