package app.couchlab.tv;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;

import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;

/**
 * Images sent from the desktop app with {@code adb push} into the app's
 * external files directory ({@code Android/data/app.couchlab.tv/files/wallpapers}).
 * Files are untrusted: size is checked before decoding and undecodable files
 * are skipped.
 */
final class Wallpapers {
    static final int MAX_FILES = 200;
    /** Refuse anything above 100 megapixels before allocating. */
    static final long MAX_PIXELS = 100_000_000L;

    private Wallpapers() {}

    static List<File> list(Context context) {
        List<File> out = new ArrayList<>();
        File dir = context.getExternalFilesDir("wallpapers");
        File[] files = dir == null ? null : dir.listFiles();
        if (files == null) {
            return out;
        }
        Arrays.sort(files);
        for (File f : files) {
            String n = f.getName().toLowerCase(Locale.ROOT);
            boolean image = n.endsWith(".png") || n.endsWith(".jpg") || n.endsWith(".jpeg") || n.endsWith(".webp");
            if (f.isFile() && image && out.size() < MAX_FILES) {
                out.add(f);
            }
        }
        return out;
    }

    /**
     * Decode at no more than about twice the target size (power-of-two
     * subsampling), so a 50 MP photo never occupies 200 MB on a TV.
     *
     * @return the bitmap, or null if the file is missing, too large or corrupt
     */
    static Bitmap decode(File f, int targetW, int targetH) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(f.getPath(), bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 || (long) bounds.outWidth * bounds.outHeight > MAX_PIXELS) {
            return null;
        }
        int sample = 1;
        while (bounds.outWidth / (sample * 2) >= targetW && bounds.outHeight / (sample * 2) >= targetH) {
            sample *= 2;
        }
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sample;
        try {
            return BitmapFactory.decodeFile(f.getPath(), opts);
        } catch (OutOfMemoryError e) {
            // A failed decode leaves the scene on its procedural fallback.
            return null;
        }
    }
}
