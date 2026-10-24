package app.couchlab.tv;

import android.service.dreams.DreamService;

/**
 * The screensaver. On Android TV it can be chosen under Settings → Screen
 * saver; Google TV has no such menu, so the desktop app's
 * "Couchlab ambient screensaver" profile sets it via
 * {@code settings put secure screensaver_components}.
 */
public final class AmbientDream extends DreamService {
    private AmbientView view;

    @Override
    public void onAttachedToWindow() {
        super.onAttachedToWindow();
        setInteractive(false);
        setFullscreen(true);
        view = new AmbientView(this, new Prefs(this).ambient());
        setContentView(view);
    }

    @Override
    public void onDetachedFromWindow() {
        view = null;
        super.onDetachedFromWindow();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (view != null) {
            view.trimMemory();
        }
    }
}
