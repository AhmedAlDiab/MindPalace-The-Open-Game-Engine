/// `android.graphics.Bitmap`, `MediaStore`, `ContentResolver`/`ContentValues`, `Environment`, and `FileProvider` stubs.
pub fn files() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "android/graphics/Bitmap.java",
            r#"package android.graphics;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.Buffer;
import java.nio.ByteBuffer;
public final class Bitmap {
    public enum Config { ARGB_8888 }
    public enum CompressFormat { PNG }
    public static byte[] lastPixels;
    public static boolean lastRecycled;
    public static Bitmap lastBitmap;
    public final int width, height;
    private byte[] pixels;
    public boolean recycled;
    private Bitmap(int width, int height) { this.width = width; this.height = height; this.pixels = new byte[width * height * 4]; }
    public static Bitmap createBitmap(int width, int height, Config config) {
        Bitmap b = new Bitmap(width, height);
        lastBitmap = b;
        lastRecycled = false;
        return b;
    }
    public void copyPixelsFromBuffer(Buffer src) {
        if (src instanceof ByteBuffer bb) {
            byte[] copy = new byte[bb.remaining()];
            bb.get(copy);
            this.pixels = copy;
            lastPixels = copy.clone();
        } else {
            throw new IllegalArgumentException("expected ByteBuffer");
        }
    }
    public boolean compress(CompressFormat format, int quality, OutputStream out) {
        try {
            out.write(pixels);
            return true;
        } catch (IOException e) {
            return false;
        }
    }
    public void recycle() { this.recycled = true; lastRecycled = true; }
}
"#,
        ),
        (
            "android/content/ContentValues.java",
            r#"package android.content;
import java.util.*;
public class ContentValues {
    public final Map<String, Object> values = new HashMap<>();
    public void put(String key, String value) { values.put(key, value); }
    public void put(String key, Integer value) { values.put(key, value); }
    public Object get(String key) { return values.get(key); }
}
"#,
        ),
        (
            "android/content/ContentResolver.java",
            r#"package android.content;
import android.net.Uri;
import java.io.*;
import java.util.*;
public class ContentResolver {
    public static final Map<String, ByteArrayOutputStream> streams = new HashMap<>();
    public static final List<ContentValues> inserts = new ArrayList<>();
    public static final List<ContentValues> updates = new ArrayList<>();
    public static void clear() { streams.clear(); inserts.clear(); updates.clear(); }
    public Uri insert(Uri base, ContentValues values) {
        inserts.add(values);
        String name = String.valueOf(values.get("_display_name"));
        Uri uri = Uri.parse(base.toString() + "/" + name);
        streams.put(uri.toString(), new ByteArrayOutputStream());
        return uri;
    }
    public OutputStream openOutputStream(Uri uri) {
        return streams.get(uri.toString());
    }
    public int update(Uri uri, ContentValues values, String where, String[] args) {
        updates.add(values);
        return 1;
    }
}
"#,
        ),
        (
            "android/os/Environment.java",
            r#"package android.os;
public final class Environment {
    public static final String DIRECTORY_PICTURES = "Pictures";
}
"#,
        ),
        (
            "android/provider/MediaStore.java",
            r#"package android.provider;
import android.net.Uri;
public final class MediaStore {
    public static final class Images {
        public static final class Media {
            public static final Uri EXTERNAL_CONTENT_URI = Uri.parse("content://media/external/images/media");
            public static final String DISPLAY_NAME = "_display_name";
            public static final String MIME_TYPE = "mime_type";
            public static final String RELATIVE_PATH = "relative_path";
            public static final String IS_PENDING = "is_pending";
        }
    }
}
"#,
        ),
        (
            "androidx/core/content/FileProvider.java",
            r#"package androidx.core.content;
import android.content.Context;
import android.net.Uri;
import java.io.File;
public final class FileProvider {
    public static String lastAuthority;
    public static File lastFile;
    public static Uri getUriForFile(Context ctx, String authority, File file) {
        lastAuthority = authority;
        lastFile = file;
        return Uri.parse("content://" + authority + "/cache/" + file.getName());
    }
}
"#,
        ),
    ]
}
