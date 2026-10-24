package app.couchlab.tv;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Bundle;
import android.provider.Settings;

import java.util.List;

import app.couchlab.tv.core.HomeModel;

/**
 * Couchlab's home screen. It is an ordinary app entry by default; it only
 * answers the Home button after the user enables "Offer Couchlab as home
 * screen" (which enables the {@code HomeAlias} intent filter).
 */
public final class HomeActivity extends Activity implements HomeView.Listener {
    private Prefs prefs;
    private HomeView view;
    private AppCatalog catalog;
    private boolean resumed;
    private final BroadcastReceiver packageChanges = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            reloadApps();
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        prefs = new Prefs(this);
        catalog = new AppCatalog(this);
        view = new HomeView(this, prefs.ambient(), this);
        view.model.setPinned(prefs.pinned());
        view.model.setRecent(prefs.recent());
        setContentView(view);
        view.requestFocus();
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        // Settings may have changed in SettingsActivity.
        view.setAmbient(prefs.ambient());
        IntentFilter f = new IntentFilter();
        f.addAction(Intent.ACTION_PACKAGE_ADDED);
        f.addAction(Intent.ACTION_PACKAGE_REMOVED);
        f.addAction(Intent.ACTION_PACKAGE_CHANGED);
        f.addDataScheme("package");
        registerReceiver(packageChanges, f);
        reloadApps();
    }

    @Override
    protected void onPause() {
        resumed = false;
        unregisterReceiver(packageChanges);
        super.onPause();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        // Home pressed while the home screen is showing: go back to the top.
        if (resumed && intent.hasCategory(Intent.CATEGORY_HOME)) {
            view.resetFocus();
        }
    }

    private void reloadApps() {
        catalog.load(new AppCatalog.Listener() {
            @Override
            public void onApps(List<HomeModel.Tile> tiles) {
                view.model.setApps(tiles);
                view.appsChanged();
            }
        });
    }

    @Override
    public void onActivate(HomeModel.Tile tile) {
        try {
            switch (tile.kind) {
                case AMBIENT:
                    startActivity(new Intent(this, AmbientActivity.class));
                    return;
                case SETTINGS:
                    startActivity(new Intent(this, SettingsActivity.class));
                    return;
                case SYSTEM_SETTINGS:
                    startActivity(new Intent(Settings.ACTION_SETTINGS));
                    return;
                case APP:
                default:
                    Intent i = AppCatalog.launchIntent(this, tile.id);
                    if (i == null) {
                        failed(tile, "can no longer be opened from the home screen");
                        return;
                    }
                    startActivity(i);
                    prefs.saveRecent(view.model.recordLaunch(tile.id));
            }
        } catch (ActivityNotFoundException e) {
            failed(tile, "is not installed or is disabled");
        } catch (SecurityException e) {
            failed(tile, "refused to open");
        }
    }

    private void failed(HomeModel.Tile tile, String why) {
        view.model.forget(tile.id);
        prefs.saveRecent(view.model.recentIds());
        view.showMessage("Couldn't open " + tile.label + ": it " + why + ".");
        reloadApps();
    }

    @Override
    public void onPinnedChanged() {
        prefs.savePinned(view.model.pinnedIds());
    }

    @Override
    public void onBackPressed() {
        if (view.handleBack()) {
            return;
        }
        // As the Home app, Back has nowhere to go; as a normal app, it exits.
        if (getIntent() != null && getIntent().hasCategory(Intent.CATEGORY_HOME)) {
            return;
        }
        super.onBackPressed();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (level >= TRIM_MEMORY_UI_HIDDEN) {
            view.trimMemory();
        }
    }

    @Override
    protected void onDestroy() {
        catalog.shutdown();
        super.onDestroy();
    }
}
