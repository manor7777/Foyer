package app.foyer.player;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Locale;

/**
 * Copies a file into the Downloads/Foyer folder without a storage permission. Android 10+ has the shared
 * Downloads collection for that; before it, the shared folder needs a permission, so the copy goes to
 * Foyer's own Download folder instead.
 */
public class Export {
    /** Returns the path the copy was saved to. */
    public static String save(Context c, String path, String name) throws Exception {
        if (Build.VERSION.SDK_INT < 29) {
            File base = c.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
            if (base == null) throw new Exception("storage is not available");
            File dir = new File(base, "Foyer");
            if (!dir.isDirectory() && !dir.mkdirs()) throw new Exception("couldn't create " + dir);
            File to = free(dir, name);
            boolean done = false;
            try (InputStream in = new FileInputStream(path); OutputStream out = new FileOutputStream(to)) {
                copy(in, out);
                done = true;
            } finally {
                if (!done) to.delete();
            }
            return to.getAbsolutePath();
        }
        ContentResolver r = c.getContentResolver();
        ContentValues v = new ContentValues();
        v.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        v.put(MediaStore.MediaColumns.MIME_TYPE, mime(name));
        v.put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/Foyer");
        Uri u = r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v);
        if (u == null) throw new Exception("insert failed");
        boolean done = false;
        try (InputStream in = new FileInputStream(path); OutputStream out = r.openOutputStream(u)) {
            copy(in, out);
            done = true;
        } finally {
            if (!done) r.delete(u, null, null);
        }
        return "Download/Foyer/" + name;
    }

    private static void copy(InputStream in, OutputStream out) throws Exception {
        byte[] buf = new byte[65536];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
    }

    /** The type that matches the extension: with a wrong one Android adds an extension of its own. */
    private static String mime(String name) {
        String ext = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        if (ext.equals("log") || ext.equals("txt")) return "text/plain";
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
        return type != null ? type : "application/octet-stream";
    }

    /** `name` in `dir`, or "name (2)" and so on if that is taken. */
    private static File free(File dir, String name) {
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        String ext = dot > 0 ? name.substring(dot) : "";
        File f = new File(dir, name);
        for (int n = 2; f.exists(); n++) f = new File(dir, stem + " (" + n + ")" + ext);
        return f;
    }
}
