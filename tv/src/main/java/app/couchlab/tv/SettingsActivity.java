package app.couchlab.tv;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Canvas;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.format.DateFormat;
import android.view.KeyEvent;
import android.view.View;

import java.util.Date;

import app.couchlab.tv.core.AmbientOverlay;
import app.couchlab.tv.core.Painter;
import app.couchlab.tv.core.SettingsModel;

/** Remote-controlled settings with a live preview of the selected scene. */
public final class SettingsActivity extends Activity {
    private Prefs prefs;
    private SettingsModel model;
    private PreviewView view;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        prefs = new Prefs(this);
        view = new PreviewView(this);
        setContentView(view);
        view.requestFocus();
    }

    @Override
    protected void onResume() {
        super.onResume();
        // Images may have arrived from the desktop app while we were away.
        model = new SettingsModel(prefs.ambient(), prefs.homeOffered(), Wallpapers.list(this).size());
        view.rebuild();
    }

    void apply(SettingsModel.Id changed) {
        switch (changed) {
            case HOME:
                prefs.setHomeOffered(model.homeOffered);
                break;
            case PREVIEW:
                startActivity(new Intent(this, AmbientActivity.class));
                break;
            default:
                prefs.saveAmbient(model.ambient);
        }
        if (changed == SettingsModel.Id.SCENE) {
            view.rebuild();
        } else {
            view.describe();
        }
    }

    private final class PreviewView extends View implements SceneSource.Invalidator {
        private final CanvasPainter painter;
        private SceneSource source;
        private final long started = SystemClock.uptimeMillis();
        private final Runnable tick = new Runnable() {
            @Override
            public void run() {
                invalidate();
            }
        };

        PreviewView(Context c) {
            super(c);
            painter = new CanvasPainter(c);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        void rebuild() {
            if (source != null) {
                source.shutdown();
            }
            source = new SceneSource(getContext(), model.ambient, this);
            source.followPlaylist = false;
            describe();
        }

        void describe() {
            SettingsModel.Option o = model.options().get(model.focus());
            setContentDescription(o.value.isEmpty() ? o.label : o.label + ", " + o.value);
            invalidate();
        }

        @Override
        public void invalidateScene() {
            postInvalidateOnAnimation();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            if (model == null || source == null) {
                return;
            }
            int w = getWidth();
            int h = getHeight();
            Painter p = painter.on(canvas);
            model.draw(p, w, h);

            // Live preview in a 16:9 frame on the right half.
            float[] r = SettingsModel.previewRect(w, h);
            float pl = r[0];
            float pt = r[1];
            float pw = r[2] - r[0];
            float ph = r[3] - r[1];
            p.roundRect(pl - 6, pt - 6, pl + pw + 6, pt + ph + 6, h * 0.008f, 0xFF05080D);
            p.save();
            p.clipRound(pl, pt, pl + pw, pt + ph, h * 0.005f);
            p.translate(pl, pt);
            double t = SceneSource.T0 + (SystemClock.uptimeMillis() - started) / 1000.0 * model.ambient.motion.speed;
            source.draw(p, pw, ph, t);
            // The clock as it will look, so size, position and backdrop can be judged here.
            long now = System.currentTimeMillis();
            String time = DateFormat.getTimeFormat(getContext()).format(new Date(now));
            AmbientOverlay.draw(p, pw, ph, now, time, null, model.ambient);
            p.restore();
            if (source.imagesMissing()) {
                p.text("No images on the TV yet", pl + pw / 2, pt + ph + h * 0.05f, h * 0.026f, 0xFF9FB0BF, false,
                        Painter.ALIGN_CENTER);
            }
            removeCallbacks(tick);
            int interval = model.ambient.effectiveFrameIntervalMs();
            if (interval > 0 && isAttachedToWindow()) {
                postDelayed(tick, interval);
            }
        }

        @Override
        public boolean onKeyDown(int keyCode, KeyEvent event) {
            SettingsModel.Id changed = null;
            switch (keyCode) {
                case KeyEvent.KEYCODE_DPAD_UP:
                    model.moveFocus(-1);
                    break;
                case KeyEvent.KEYCODE_DPAD_DOWN:
                    model.moveFocus(1);
                    break;
                case KeyEvent.KEYCODE_DPAD_LEFT:
                    changed = model.change(-1);
                    break;
                case KeyEvent.KEYCODE_DPAD_RIGHT:
                case KeyEvent.KEYCODE_DPAD_CENTER:
                case KeyEvent.KEYCODE_ENTER:
                    changed = model.change(1);
                    break;
                default:
                    return super.onKeyDown(keyCode, event);
            }
            if (changed != null) {
                apply(changed);
            } else {
                describe();
            }
            return true;
        }

        @Override
        protected void onDetachedFromWindow() {
            super.onDetachedFromWindow();
            removeCallbacks(tick);
            if (source != null) {
                source.shutdown();
            }
        }
    }
}
