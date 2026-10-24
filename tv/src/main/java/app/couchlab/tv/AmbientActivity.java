package app.couchlab.tv;

import android.app.Activity;
import android.os.Bundle;
import android.view.KeyEvent;

import app.couchlab.tv.core.AmbientSettings;
import app.couchlab.tv.core.Scenes;

/**
 * The ambient scene as a normal screen: opened from the home screen, from
 * settings, or by the desktop app (which also uses it for the rendering
 * benchmark, passing {@code --es scene <id>}). Back, Home or OK leaves it.
 */
public final class AmbientActivity extends Activity {
    private AmbientView view;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        AmbientSettings settings = new Prefs(this).ambient();
        String scene = getIntent().getStringExtra("scene");
        if (scene != null && Scenes.isKnown(scene)) {
            // An explicit scene (the desktop's rendering test) must not be replaced by the playlist,
            // nor rendered at reduced quality, or the measurement would not be comparable.
            settings.sceneId = scene;
            settings.playlist = AmbientSettings.Playlist.OFF;
            settings.quality = AmbientSettings.Quality.FULL;
            // A fixed frame rate (33 ms) gives the desktop a known budget to judge frame times against.
            settings.motion = AmbientSettings.Motion.NORMAL;
        }
        view = new AmbientView(this, settings);
        setContentView(view);
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_DPAD_CENTER || keyCode == KeyEvent.KEYCODE_ENTER) {
            finish();
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        view.trimMemory();
    }
}
