package app.couchlab.tv.core;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * State of the home screen, independent of Android: which tiles exist, how
 * they are grouped into rows, where focus is, and the pin/move interactions.
 */
public final class HomeModel {
    public enum Kind { APP, AMBIENT, SETTINGS, SYSTEM_SETTINGS }

    public enum Mode { NORMAL, MOVE }

    public static final int MAX_PINNED = 10;
    public static final int MAX_RECENT = 6;

    public static final class Tile {
        public final String id;
        public final String label;
        public final Kind kind;
        /** Platform image handle (banner or icon), or null to draw a generated tile. */
        public Object banner;
        public int bannerWidth;
        public int bannerHeight;
        /** True when the image is a square icon rather than a 16:9 banner. */
        public boolean bannerIsIcon;

        public Tile(String id, String label, Kind kind) {
            this.id = id;
            this.label = label;
            this.kind = kind;
        }
    }

    public static final class Row {
        public final String title;
        public final List<Tile> tiles;
        /** Which section the row belongs to, for pin and move logic. */
        public final String section;

        Row(String title, String section, List<Tile> tiles) {
            this.title = title;
            this.section = section;
            this.tiles = tiles;
        }
    }

    public static final String PINNED = "pinned";
    public static final String RECENT = "recent";
    public static final String APPS = "apps";
    public static final String COUCHLAB = "couchlab";

    private static final java.util.Comparator<Tile> BY_LABEL = new java.util.Comparator<Tile>() {
        @Override
        public int compare(Tile a, Tile b) {
            return a.label.compareToIgnoreCase(b.label);
        }
    };

    private final List<Tile> apps = new ArrayList<>();
    private final List<String> pinned = new ArrayList<>();
    private final List<String> recent = new ArrayList<>();
    private final List<Tile> utilities;
    private final List<Row> rows = new ArrayList<>();
    private int columns = 6;
    private Mode mode = Mode.NORMAL;
    public final FocusGrid grid = new FocusGrid();

    public HomeModel() {
        List<Tile> u = new ArrayList<>();
        u.add(new Tile("couchlab:ambient", "Ambient", Kind.AMBIENT));
        u.add(new Tile("couchlab:settings", "Couchlab settings", Kind.SETTINGS));
        u.add(new Tile("couchlab:system", "TV settings", Kind.SYSTEM_SETTINGS));
        utilities = Collections.unmodifiableList(u);
        rebuild();
    }

    public void setApps(List<Tile> list) {
        String focusedId = focusedId();
        boolean firstApps = apps.isEmpty();
        apps.clear();
        apps.addAll(list);
        Collections.sort(apps, BY_LABEL);
        rebuild();
        if (firstApps) {
            // The catalogue loads asynchronously; start on the first app, not on Couchlab's own tiles.
            grid.reset();
        } else {
            refocus(focusedId);
        }
    }

    public void setPinned(List<String> ids) {
        pinned.clear();
        for (String id : ids) {
            if (!pinned.contains(id) && pinned.size() < MAX_PINNED) {
                pinned.add(id);
            }
        }
        rebuild();
    }

    public void setRecent(List<String> ids) {
        recent.clear();
        recent.addAll(ids);
        rebuild();
    }

    public void setColumns(int c) {
        if (c != columns && c > 0) {
            String focusedId = focusedId();
            columns = c;
            rebuild();
            refocus(focusedId);
        }
    }

    public List<String> pinnedIds() {
        return new ArrayList<>(pinned);
    }

    public List<Row> rows() {
        return Collections.unmodifiableList(rows);
    }

    public Mode mode() {
        return mode;
    }

    public boolean hasApps() {
        return !apps.isEmpty();
    }

    public Tile focused() {
        if (grid.isEmpty()) {
            return null;
        }
        return rows.get(grid.row()).tiles.get(grid.column());
    }

    public Row focusedRow() {
        return grid.isEmpty() ? null : rows.get(grid.row());
    }

    public List<String> recentIds() {
        return new ArrayList<>(recent);
    }

    public boolean isPinned(String id) {
        return pinned.contains(id);
    }

    /** Record a launch for the Recent row. */
    public List<String> recordLaunch(String id) {
        recent.remove(id);
        recent.add(0, id);
        while (recent.size() > MAX_RECENT) {
            recent.remove(recent.size() - 1);
        }
        String focusedId = focusedId();
        rebuild();
        refocus(focusedId);
        return new ArrayList<>(recent);
    }

    /**
     * Long-press OK. On an unpinned app: pin it. On a pinned tile in the
     * Pinned row: enter move mode. Returns a short message for the user, or
     * null if nothing happened.
     */
    public String longPress() {
        Tile t = focused();
        if (t == null || t.kind != Kind.APP) {
            return null;
        }
        Row row = focusedRow();
        if (PINNED.equals(row.section)) {
            mode = Mode.MOVE;
            return "Moving " + t.label + ". Left and right to move, Down to unpin, OK when done.";
        }
        if (pinned.contains(t.id)) {
            return t.label + " is already pinned.";
        }
        if (pinned.size() >= MAX_PINNED) {
            return "You can pin up to " + MAX_PINNED + " apps. Unpin one first.";
        }
        pinned.add(t.id);
        rebuild();
        refocus(t.id);
        return "Pinned " + t.label + ".";
    }

    /**
     * Key handling in move mode. Returns true if the key was consumed.
     */
    public boolean moveModeKey(FocusGrid.Direction d) {
        if (mode != Mode.MOVE) {
            return false;
        }
        Tile t = focused();
        int i = pinned.indexOf(t.id);
        if (i < 0) {
            mode = Mode.NORMAL;
            return false;
        }
        switch (d) {
            case LEFT:
                if (i > 0) {
                    Collections.swap(pinned, i, i - 1);
                }
                break;
            case RIGHT:
                if (i < pinned.size() - 1) {
                    Collections.swap(pinned, i, i + 1);
                }
                break;
            case DOWN:
                pinned.remove(i);
                mode = Mode.NORMAL;
                rebuild();
                refocus(t.id);
                return true;
            case UP:
                return true;
            default:
                break;
        }
        rebuild();
        refocus(t.id);
        return true;
    }

    public void endMove() {
        mode = Mode.NORMAL;
    }

    /** Forget an app that could not be launched so it disappears from Recent. */
    public void forget(String id) {
        recent.remove(id);
        rebuild();
    }

    private String focusedId() {
        Tile t = focused();
        return t == null ? null : t.id;
    }

    /** Focus the first occurrence of a tile id, preferring the current row. */
    private void refocus(String id) {
        if (id == null) {
            return;
        }
        int current = grid.row();
        if (current >= 0 && current < rows.size()) {
            List<Tile> tiles = rows.get(current).tiles;
            for (int c = 0; c < tiles.size(); c++) {
                if (tiles.get(c).id.equals(id)) {
                    grid.focus(current, c);
                    return;
                }
            }
        }
        for (int r = 0; r < rows.size(); r++) {
            List<Tile> tiles = rows.get(r).tiles;
            for (int c = 0; c < tiles.size(); c++) {
                if (tiles.get(c).id.equals(id)) {
                    grid.focus(r, c);
                    return;
                }
            }
        }
    }

    private Tile app(String id) {
        for (Tile t : apps) {
            if (t.id.equals(id)) {
                return t;
            }
        }
        return null;
    }

    private void rebuild() {
        rows.clear();
        List<Tile> pinnedTiles = new ArrayList<>();
        for (String id : pinned) {
            Tile t = app(id);
            // Pinned apps that are currently missing stay pinned but are not shown.
            if (t != null) {
                pinnedTiles.add(t);
            }
        }
        if (!pinnedTiles.isEmpty()) {
            rows.add(new Row("Pinned", PINNED, pinnedTiles));
        }
        List<Tile> recentTiles = new ArrayList<>();
        for (String id : recent) {
            Tile t = app(id);
            if (t != null && !pinned.contains(id) && recentTiles.size() < columns) {
                recentTiles.add(t);
            }
        }
        if (!recentTiles.isEmpty()) {
            rows.add(new Row("Recently opened", RECENT, recentTiles));
        }
        for (int i = 0; i < apps.size(); i += columns) {
            rows.add(new Row(i == 0 ? "All apps" : null, APPS, apps.subList(i, Math.min(apps.size(), i + columns))));
        }
        if (apps.isEmpty()) {
            rows.add(new Row("All apps", APPS, Collections.<Tile>emptyList()));
        }
        rows.add(new Row("Couchlab", COUCHLAB, utilities));
        int[] lengths = new int[rows.size()];
        for (int r = 0; r < rows.size(); r++) {
            lengths[r] = rows.get(r).tiles.size();
        }
        grid.setRows(lengths);
    }
}
