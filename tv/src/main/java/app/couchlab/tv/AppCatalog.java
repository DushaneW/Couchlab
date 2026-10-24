package app.couchlab.tv;

import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.drawable.Drawable;
import android.os.Handler;
import android.os.Looper;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import app.couchlab.tv.core.HomeModel;

/**
 * Apps that can be opened from a TV home screen, with their banners. The
 * package manager is queried off the main thread; results are delivered on
 * the main thread. Banners are kept as the package manager's drawables
 * (no extra bitmap copies).
 */
final class AppCatalog {
    interface Listener {
        void onApps(List<HomeModel.Tile> tiles);
    }

    private final Context context;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private int generation;

    AppCatalog(Context context) {
        this.context = context.getApplicationContext();
    }

    void load(final Listener listener) {
        final int gen = ++generation;
        worker.execute(new Runnable() {
            @Override
            public void run() {
                final List<HomeModel.Tile> tiles = query();
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        // A newer load superseded this one (packages changed meanwhile).
                        if (gen == generation) {
                            listener.onApps(tiles);
                        }
                    }
                });
            }
        });
    }

    private List<HomeModel.Tile> query() {
        PackageManager pm = context.getPackageManager();
        Map<String, HomeModel.Tile> byPackage = new LinkedHashMap<>();
        addAll(pm, "android.intent.category.LEANBACK_LAUNCHER", byPackage);
        // Phone-style apps sideloaded onto TVs only have a LAUNCHER entry.
        addAll(pm, Intent.CATEGORY_LAUNCHER, byPackage);
        return new ArrayList<>(byPackage.values());
    }

    private void addAll(PackageManager pm, String category, Map<String, HomeModel.Tile> out) {
        Intent intent = new Intent(Intent.ACTION_MAIN).addCategory(category);
        List<ResolveInfo> infos = pm.queryIntentActivities(intent, 0);
        for (ResolveInfo ri : infos) {
            ActivityInfo ai = ri.activityInfo;
            if (ai == null || out.containsKey(ai.packageName) || context.getPackageName().equals(ai.packageName)) {
                continue;
            }
            CharSequence label = ri.loadLabel(pm);
            HomeModel.Tile t = new HomeModel.Tile(ai.packageName, label == null ? ai.packageName : label.toString().trim(),
                    HomeModel.Kind.APP);
            Drawable banner = ai.loadBanner(pm);
            if (banner == null) {
                banner = ai.applicationInfo.loadBanner(pm);
            }
            if (banner != null) {
                t.banner = banner;
                t.bannerWidth = banner.getIntrinsicWidth();
                t.bannerHeight = banner.getIntrinsicHeight();
            } else {
                Drawable icon = ri.loadIcon(pm);
                if (icon != null) {
                    t.banner = icon;
                    t.bannerIsIcon = true;
                    t.bannerWidth = icon.getIntrinsicWidth();
                    t.bannerHeight = icon.getIntrinsicHeight();
                }
            }
            out.put(ai.packageName, t);
        }
    }

    /** Intent that opens a package from the TV home screen, or null if it has none any more. */
    static Intent launchIntent(Context context, String packageName) {
        PackageManager pm = context.getPackageManager();
        Intent i = pm.getLeanbackLaunchIntentForPackage(packageName);
        if (i == null) {
            i = pm.getLaunchIntentForPackage(packageName);
        }
        if (i != null) {
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        }
        return i;
    }

    void shutdown() {
        worker.shutdownNow();
    }
}
