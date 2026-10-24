package app.couchlab.tv.core;

import java.util.Arrays;

/**
 * Directional focus over rows of different lengths, independent of Android.
 *
 * Moving up or down keeps the column the user was in when they left a row
 * (so Down, Down, Up returns to the same tile), clamped to the target row's
 * length. Empty rows are skipped. Movement never wraps.
 */
public final class FocusGrid {
    public enum Direction { UP, DOWN, LEFT, RIGHT }

    private int[] rowLengths = new int[0];
    private int[] rememberedColumn = new int[0];
    private int row = -1;
    private int column = -1;

    /** Replace the rows, keeping focus as close as possible to where it was. */
    public void setRows(int[] lengths) {
        int[] previousMemory = rememberedColumn;
        rowLengths = lengths.clone();
        rememberedColumn = new int[lengths.length];
        for (int r = 0; r < lengths.length; r++) {
            rememberedColumn[r] = r < previousMemory.length ? previousMemory[r] : -1;
        }
        if (row < 0 || row >= rowLengths.length || rowLengths[row] == 0) {
            row = firstNonEmptyFrom(Math.max(0, row), 1);
            if (row < 0) {
                row = firstNonEmptyFrom(rowLengths.length - 1, -1);
            }
        }
        column = row < 0 ? -1 : clamp(column < 0 ? 0 : column, rowLengths[row]);
    }

    public boolean isEmpty() {
        return row < 0;
    }

    public int row() {
        return row;
    }

    public int column() {
        return column;
    }

    public int[] rowLengths() {
        return rowLengths.clone();
    }

    /** @return true if focus moved. */
    public boolean move(Direction d) {
        if (row < 0) {
            return false;
        }
        switch (d) {
            case LEFT:
                if (column > 0) {
                    column--;
                    rememberedColumn[row] = column;
                    return true;
                }
                return false;
            case RIGHT:
                if (column < rowLengths[row] - 1) {
                    column++;
                    rememberedColumn[row] = column;
                    return true;
                }
                return false;
            case UP:
            case DOWN:
                int target = firstNonEmptyFrom(row + (d == Direction.UP ? -1 : 1), d == Direction.UP ? -1 : 1);
                if (target < 0) {
                    return false;
                }
                rememberedColumn[row] = column;
                row = target;
                // A row never visited takes the current column, which matches what is visually below/above.
                column = clamp(rememberedColumn[target] >= 0 ? rememberedColumn[target] : column, rowLengths[target]);
                return true;
            default:
                return false;
        }
    }

    /** Put focus on a specific tile, e.g. after the user reorders. */
    public void focus(int r, int c) {
        if (r < 0 || r >= rowLengths.length || rowLengths[r] == 0) {
            return;
        }
        row = r;
        column = clamp(c, rowLengths[r]);
        rememberedColumn[r] = column;
    }

    /** Back to the first tile of the first row (pressing Home on the home screen). */
    public void reset() {
        Arrays.fill(rememberedColumn, -1);
        row = firstNonEmptyFrom(0, 1);
        column = row < 0 ? -1 : 0;
    }

    private int firstNonEmptyFrom(int start, int step) {
        for (int r = start; r >= 0 && r < rowLengths.length; r += step) {
            if (rowLengths[r] > 0) {
                return r;
            }
        }
        return -1;
    }

    private static int clamp(int c, int length) {
        return Math.max(0, Math.min(c, length - 1));
    }
}
