package app.couchlab.tv;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;

import java.io.File;
import java.io.FileNotFoundException;
import java.util.List;

/**
 * Receives images from Couchlab on the computer:
 * {@code adb shell content write --uri content://app.couchlab.tv.wallpapers/<name>.png < file}.
 *
 * Needed because from Android 11 the adb shell may not write into another
 * app's {@code Android/data} folder (found on the Android TV 11 emulator), so
 * {@code adb push} there fails. Only the shell can use this provider: it
 * requires WRITE_SECURE_SETTINGS, which adb's shell holds and ordinary apps
 * cannot obtain. It only writes; names are restricted to simple image file
 * names in the wallpapers folder, and files are checked again when decoded.
 */
public final class WallpaperProvider extends ContentProvider {
    static final String AUTHORITY = "app.couchlab.tv.wallpapers";

    @Override
    public boolean onCreate() {
        return true;
    }

    /** A plain image file name, or null. */
    static String safeName(Uri uri) {
        List<String> segments = uri.getPathSegments();
        if (segments.size() != 1) {
            return null;
        }
        String name = segments.get(0);
        return name.matches("[A-Za-z0-9_-]{1,40}\\.(png|jpg|jpeg|webp)") ? name : null;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!mode.contains("w") || mode.contains("r")) {
            throw new FileNotFoundException("write only");
        }
        String name = safeName(uri);
        File dir = getContext() == null ? null : getContext().getExternalFilesDir("wallpapers");
        if (name == null || dir == null) {
            throw new FileNotFoundException("invalid wallpaper name");
        }
        if (Wallpapers.list(getContext()).size() >= Wallpapers.MAX_FILES) {
            throw new FileNotFoundException("too many wallpapers");
        }
        return ParcelFileDescriptor.open(new File(dir, name),
                ParcelFileDescriptor.MODE_WRITE_ONLY | ParcelFileDescriptor.MODE_CREATE
                        | ParcelFileDescriptor.MODE_TRUNCATE);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sortOrder) {
        return null;
    }

    @Override
    public String getType(Uri uri) {
        return null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] args) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] args) {
        return 0;
    }
}
