package app.couchlab.tv;

import android.content.ComponentName;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;

import java.util.List;

import app.couchlab.tv.core.AmbientSettings;
import app.couchlab.tv.core.Codec;
import app.couchlab.tv.core.HomeModel;

/** SharedPreferences storage; all decoding goes through {@link Codec}, which tolerates corruption. */
final class Prefs {
    private static final String FILE = "couchlab";
    static final String HOME_ALIAS = "app.couchlab.tv.HomeAlias";

    private final Context context;
    private final SharedPreferences sp;

    Prefs(Context context) {
        this.context = context.getApplicationContext();
        this.sp = this.context.getSharedPreferences(FILE, Context.MODE_PRIVATE);
    }

    AmbientSettings ambient() {
        return AmbientSettings.fromMap(Codec.decodeMap(safeString("ambient")));
    }

    void saveAmbient(AmbientSettings s) {
        sp.edit().putString("ambient", Codec.encodeMap(s.toMap())).apply();
    }

    List<String> pinned() {
        return Codec.decodePackages(safeString("pinned"), HomeModel.MAX_PINNED);
    }

    void savePinned(List<String> ids) {
        sp.edit().putString("pinned", Codec.encodeList(ids)).apply();
    }

    List<String> recent() {
        return Codec.decodePackages(safeString("recent"), HomeModel.MAX_RECENT);
    }

    void saveRecent(List<String> ids) {
        sp.edit().putString("recent", Codec.encodeList(ids)).apply();
    }

    /** A value of the wrong type (e.g. written by a future version) reads as absent. */
    private String safeString(String key) {
        try {
            return sp.getString(key, null);
        } catch (ClassCastException e) {
            return null;
        }
    }

    boolean homeOffered() {
        int state = context.getPackageManager().getComponentEnabledSetting(new ComponentName(context, HOME_ALIAS));
        return state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED;
    }

    /**
     * Enable or disable the HOME intent filter. Disabled by default so
     * installing Couchlab never changes what the Home button does.
     */
    void setHomeOffered(boolean offered) {
        context.getPackageManager().setComponentEnabledSetting(
                new ComponentName(context, HOME_ALIAS),
                offered ? PackageManager.COMPONENT_ENABLED_STATE_ENABLED : PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP);
    }
}
