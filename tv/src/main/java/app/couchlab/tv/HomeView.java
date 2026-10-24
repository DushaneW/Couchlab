package app.couchlab.tv;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.text.format.DateFormat;
import android.view.KeyEvent;
import android.view.View;
import android.view.animation.DecelerateInterpolator;

import java.util.Date;

import app.couchlab.tv.core.AmbientSettings;
import app.couchlab.tv.core.FocusGrid;
import app.couchlab.tv.core.HomeModel;
import app.couchlab.tv.core.HomeRenderer;

/**
 * The home screen as one custom-drawn view. All focus logic lives in
 * {@link HomeModel}/{@link FocusGrid}; this class maps remote keys to it,
 * animates, and draws. The background scene is rendered once into a bitmap
 * and reused, so an idle home screen costs one redraw per minute (clock).
 */
final class HomeView extends View implements SceneSource.Invalidator {
    interface Listener {
        void onActivate(HomeModel.Tile tile);

        /** The pinned list changed and should be saved. */
        void onPinnedChanged();
    }

    final HomeModel model = new HomeModel();
    private final HomeRenderer.Frame frame = new HomeRenderer.Frame();
    private final CanvasPainter painter;
    private final Listener listener;
    private SceneSource background;
    private Bitmap backgroundCache;
    private boolean backgroundDirty = true;
    private final Paint blit = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Rect dst = new Rect();
    private ValueAnimator focusAnim;
    private ValueAnimator scrollAnim;
    private boolean longPressed;
    private final Runnable clockTick = new Runnable() {
        @Override
        public void run() {
            invalidate();
        }
    };
    private final Runnable clearMessage = new Runnable() {
        @Override
        public void run() {
            frame.message = null;
            invalidate();
        }
    };

    HomeView(Context context, AmbientSettings settings, Listener listener) {
        super(context);
        this.listener = listener;
        this.painter = new CanvasPainter(context);
        this.background = new SceneSource(context, settings, this);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    void setAmbient(AmbientSettings settings) {
        background.shutdown();
        background = new SceneSource(getContext(), settings, this);
        backgroundDirty = true;
        invalidate();
    }

    @Override
    public void invalidateScene() {
        // An image finished decoding (or is fading in): rebuild the cached background.
        backgroundDirty = true;
        postInvalidateOnAnimation();
    }

    void showMessage(String message) {
        frame.message = message;
        removeCallbacks(clearMessage);
        postDelayed(clearMessage, 3500);
        announceForAccessibility(message);
        invalidate();
    }

    /** Home pressed while already home: back to the top. */
    void resetFocus() {
        model.endMove();
        model.grid.reset();
        frame.prevRow = -1;
        animateScroll(0);
        describeFocus();
        invalidate();
    }

    void appsChanged() {
        model.setColumns(HomeRenderer.columnsFor(Math.max(1, getWidth()), Math.max(1, getHeight())));
        describeFocus();
        invalidate();
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        model.setColumns(HomeRenderer.columnsFor(w, h));
        backgroundDirty = true;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        int w = getWidth();
        int h = getHeight();
        if (w == 0 || h == 0) {
            return;
        }
        if (backgroundDirty || backgroundCache == null) {
            renderBackground(w, h);
        }
        dst.set(0, 0, w, h);
        canvas.drawBitmap(backgroundCache, null, dst, blit);

        long now = System.currentTimeMillis();
        Date d = new Date(now);
        frame.time = DateFormat.getTimeFormat(getContext()).format(d);
        frame.date = DateFormat.format("EEEE d MMMM", d).toString();
        HomeRenderer.draw(painter.on(canvas), w, h, model, frame);

        removeCallbacks(clockTick);
        postDelayed(clockTick, 60_000L - now % 60_000L + 50);
    }

    /** The background is the user's ambient scene, frozen, at half resolution (it sits under a scrim). */
    private void renderBackground(int w, int h) {
        int bw = Math.max(1, w / 2);
        int bh = Math.max(1, h / 2);
        if (backgroundCache == null || backgroundCache.getWidth() != bw || backgroundCache.getHeight() != bh) {
            if (backgroundCache != null) {
                backgroundCache.recycle();
            }
            backgroundCache = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888);
        }
        CanvasPainter p = new CanvasPainter(getContext()).on(new Canvas(backgroundCache));
        background.draw(p, bw, bh, SceneSource.T0);
        backgroundDirty = false;
    }

    // ------------------------------------------------------------ keys

    private static FocusGrid.Direction direction(int keyCode) {
        switch (keyCode) {
            case KeyEvent.KEYCODE_DPAD_UP:
                return FocusGrid.Direction.UP;
            case KeyEvent.KEYCODE_DPAD_DOWN:
                return FocusGrid.Direction.DOWN;
            case KeyEvent.KEYCODE_DPAD_LEFT:
                return FocusGrid.Direction.LEFT;
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                return FocusGrid.Direction.RIGHT;
            default:
                return null;
        }
    }

    private static boolean isSelect(int keyCode) {
        return keyCode == KeyEvent.KEYCODE_DPAD_CENTER || keyCode == KeyEvent.KEYCODE_ENTER
                || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER || keyCode == KeyEvent.KEYCODE_BUTTON_A;
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        FocusGrid.Direction d = direction(keyCode);
        if (d != null) {
            if (model.mode() == HomeModel.Mode.MOVE) {
                int rowBefore = model.grid.row();
                model.moveModeKey(d);
                listener.onPinnedChanged();
                if (model.mode() == HomeModel.Mode.NORMAL && model.grid.row() != rowBefore) {
                    animateScroll(HomeRenderer.targetScroll(model, getWidth(), getHeight(),
                            HomeRenderer.columnsFor(getWidth(), getHeight()), frame.scrollY));
                }
                describeFocus();
                invalidate();
                return true;
            }
            int row = model.grid.row();
            int col = model.grid.column();
            if (model.grid.move(d)) {
                startFocusAnimation(row, col);
                animateScroll(HomeRenderer.targetScroll(model, getWidth(), getHeight(),
                        HomeRenderer.columnsFor(getWidth(), getHeight()), frame.scrollY));
                describeFocus();
            }
            // Consume even at the edges so focus never escapes to nothing.
            return true;
        }
        if (isSelect(keyCode)) {
            if (event.getRepeatCount() == 0) {
                event.startTracking();
                longPressed = false;
            }
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public boolean onKeyLongPress(int keyCode, KeyEvent event) {
        if (isSelect(keyCode)) {
            longPressed = true;
            String msg = model.longPress();
            if (msg != null) {
                listener.onPinnedChanged();
                showMessage(msg);
            }
            return true;
        }
        return super.onKeyLongPress(keyCode, event);
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        if (isSelect(keyCode)) {
            boolean wasLong = longPressed || (event.getFlags() & KeyEvent.FLAG_CANCELED_LONG_PRESS) != 0;
            longPressed = false;
            if (wasLong) {
                return true;
            }
            if (model.mode() == HomeModel.Mode.MOVE) {
                model.endMove();
                invalidate();
                return true;
            }
            HomeModel.Tile t = model.focused();
            if (t != null) {
                listener.onActivate(t);
            }
            return true;
        }
        return super.onKeyUp(keyCode, event);
    }

    /** Back leaves move mode; returns true if it did. */
    boolean handleBack() {
        if (model.mode() == HomeModel.Mode.MOVE) {
            model.endMove();
            invalidate();
            return true;
        }
        return false;
    }

    private void describeFocus() {
        HomeModel.Tile t = model.focused();
        if (t != null) {
            setContentDescription(t.label);
            sendAccessibilityEvent(android.view.accessibility.AccessibilityEvent.TYPE_VIEW_FOCUSED);
        }
    }

    // ------------------------------------------------------- animation

    private void startFocusAnimation(int prevRow, int prevCol) {
        frame.prevRow = prevRow;
        frame.prevCol = prevCol;
        if (focusAnim != null) {
            focusAnim.cancel();
        }
        focusAnim = ValueAnimator.ofFloat(0f, 1f);
        focusAnim.setDuration(170);
        focusAnim.addUpdateListener(new ValueAnimator.AnimatorUpdateListener() {
            @Override
            public void onAnimationUpdate(ValueAnimator a) {
                frame.focusT = (Float) a.getAnimatedValue();
                invalidate();
            }
        });
        focusAnim.start();
    }

    private void animateScroll(float target) {
        if (Math.abs(target - frame.scrollY) < 0.5f) {
            return;
        }
        if (scrollAnim != null) {
            scrollAnim.cancel();
        }
        scrollAnim = ValueAnimator.ofFloat(frame.scrollY, target);
        scrollAnim.setDuration(220);
        scrollAnim.setInterpolator(new DecelerateInterpolator());
        scrollAnim.addUpdateListener(new ValueAnimator.AnimatorUpdateListener() {
            @Override
            public void onAnimationUpdate(ValueAnimator a) {
                frame.scrollY = (Float) a.getAnimatedValue();
                invalidate();
            }
        });
        scrollAnim.start();
    }

    @Override
    protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        removeCallbacks(clockTick);
        removeCallbacks(clearMessage);
        background.shutdown();
    }

    void trimMemory() {
        background.release();
        if (backgroundCache != null) {
            backgroundCache.recycle();
            backgroundCache = null;
        }
        backgroundDirty = true;
    }
}
