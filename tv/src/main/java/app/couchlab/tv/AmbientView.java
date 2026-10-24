package app.couchlab.tv;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.os.SystemClock;
import android.text.format.DateFormat;
import android.util.Log;
import android.view.Choreographer;
import android.view.View;

import java.util.Date;

import app.couchlab.tv.core.AdaptiveQuality;
import app.couchlab.tv.core.FramePacer;
import app.couchlab.tv.core.AmbientOverlay;
import app.couchlab.tv.core.AmbientSettings;

/**
 * Full-screen ambient scene with clock. Redraws only as often as the motion
 * setting requires; with motion off it wakes once a minute for the clock.
 * Used by both the screensaver ({@link AmbientDream}) and {@link AmbientActivity}.
 */
final class AmbientView extends View implements SceneSource.Invalidator {
    private final CanvasPainter painter;
    private final SceneSource source;
    private final AmbientSettings settings;
    private final long startedAt = SystemClock.uptimeMillis();
    private final Paint blit = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Rect dst = new Rect();
    private final AdaptiveQuality quality = new AdaptiveQuality();
    private Bitmap lowPowerBuffer;
    private CanvasPainter bufferPainter;
    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            invalidate();
        }
    };
    private final FramePacer pacer = new FramePacer();
    private boolean pacing;
    private long lastFrameAt;
    /** Runs on every display refresh while the scene moves and draws on the due ones. */
    private final Choreographer.FrameCallback frame = new Choreographer.FrameCallback() {
        @Override
        public void doFrame(long frameTimeNanos) {
            int interval = settings.effectiveFrameIntervalMs();
            if (!isAttachedToWindow() || interval <= 0) {
                pacing = false;
                return;
            }
            if (pacer.due(frameTimeNanos, interval)) {
                invalidate();
            }
            Choreographer.getInstance().postFrameCallback(this);
        }
    };

    AmbientView(Context context, AmbientSettings settings) {
        super(context);
        this.settings = settings;
        this.painter = new CanvasPainter(context);
        this.source = new SceneSource(context, settings, this);
        setKeepScreenOn(true);
        setContentDescription("Couchlab ambient scene");
    }

    @Override
    public void invalidateScene() {
        postInvalidateOnAnimation();
    }

    double sceneTime() {
        double elapsed = (SystemClock.uptimeMillis() - startedAt) / 1000.0;
        return SceneSource.T0 + elapsed * settings.motion.speed;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        int w = getWidth();
        int h = getHeight();
        if (w == 0 || h == 0) {
            return;
        }
        double t = sceneTime();
        long frameAt = SystemClock.elapsedRealtimeNanos();
        if (lastFrameAt > 0) {
            boolean switched = quality.record(settings, frameAt - lastFrameAt, settings.effectiveFrameIntervalMs());
            if (switched) {
                // Kept in the log so a slow TV can be diagnosed from the computer (adb logcat -s Couchlab).
                Log.i("Couchlab", "Rendering switched to low power: frames too far apart for the "
                        + settings.effectiveFrameIntervalMs() + " ms target");
            }
        }
        lastFrameAt = frameAt;
        if (settings.lowPowerActive()) {
            int bw = Math.max(1, Math.round(w * settings.renderScale()));
            int bh = Math.max(1, Math.round(h * settings.renderScale()));
            if (lowPowerBuffer == null || lowPowerBuffer.getWidth() != bw || lowPowerBuffer.getHeight() != bh) {
                releaseBuffer();
                lowPowerBuffer = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888);
                bufferPainter = new CanvasPainter(getContext());
            }
            source.draw(bufferPainter.on(new Canvas(lowPowerBuffer)), bw, bh, t);
            dst.set(0, 0, w, h);
            canvas.drawBitmap(lowPowerBuffer, null, dst, blit);
        } else {
            releaseBuffer();
            source.draw(painter.on(canvas), w, h, t);
        }
        long now = System.currentTimeMillis();
        Date d = new Date(now);
        String time = DateFormat.getTimeFormat(getContext()).format(d);
        String date = DateFormat.format("EEEE d MMMM", d).toString();
        AmbientOverlay.draw(painter.on(canvas), w, h, now, time, date, settings);
        scheduleNext(now);
    }

    private void scheduleNext(long now) {
        removeCallbacks(tick);
        if (!isAttachedToWindow()) {
            return;
        }
        int interval = settings.effectiveFrameIntervalMs();
        if (interval > 0) {
            if (!pacing) {
                pacing = true;
                pacer.reset();
                Choreographer.getInstance().postFrameCallback(frame);
            }
        } else {
            // Still picture: only the clock changes, on the minute (playlist slots are whole minutes too).
            postDelayed(tick, 60_000L - now % 60_000L + 50);
        }
    }

    private void releaseBuffer() {
        if (lowPowerBuffer != null) {
            lowPowerBuffer.recycle();
            lowPowerBuffer = null;
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        removeCallbacks(tick);
        Choreographer.getInstance().removeFrameCallback(frame);
        pacing = false;
        releaseBuffer();
        source.shutdown();
    }

    /** Called on memory pressure; images are decoded again when needed. */
    void trimMemory() {
        releaseBuffer();
        source.release();
    }
}
