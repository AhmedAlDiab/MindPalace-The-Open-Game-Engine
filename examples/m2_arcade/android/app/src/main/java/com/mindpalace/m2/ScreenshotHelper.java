package com.mindpalace.m2;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;

import androidx.core.content.FileProvider;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;

/**
 * Encodes raw RGBA8 captures into PNG, saves them via scoped storage
 * ({@link MediaStore} on API 29+, app-specific pictures dir on API 27–28),
 * and optionally launches the Android share sheet via {@link FileProvider}.
 * Requires zero storage permissions and zero network permissions.
 */
final class ScreenshotHelper {
    static final long MAX_EXPECTED_BYTES = 48L * 1024L * 1024L;

    private ScreenshotHelper() {}

    static String handle(Activity activity, JSONObject json) {
        String label = sanitizeLabel(json == null ? "" : json.optString("label", "capture"));
        String action = json == null ? "save" : json.optString("action", "save");
        String filePath = json == null ? "" : json.optString("file", "");
        int width = json == null ? 0 : json.optInt("width", 0);
        int height = json == null ? 0 : json.optInt("height", 0);
        if (filePath.isEmpty() || width <= 0 || height <= 0) {
            return replyJson(false, label, null, "invalid_screenshot_request");
        }
        File rgbaFile = new File(filePath);
        boolean owned = false;
        try {
            if (!isUnderDir(rgbaFile, activity.getFilesDir())
                    && !isUnderDir(rgbaFile, activity.getCacheDir())) {
                return replyJson(false, label, null, "path_outside_app_storage");
            }
            owned = true;
            long expectedBytes = (long) width * (long) height * 4L;
            if (expectedBytes <= 0 || expectedBytes > MAX_EXPECTED_BYTES) {
                return replyJson(false, label, null, "invalid_dimensions");
            }
            byte[] rgba = readExact(rgbaFile, (int) expectedBytes);
            Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            // Bitmap.copyPixelsFromBuffer expects RGBA byte order directly into ARGB_8888.
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(rgba));
            String fileName = label + "_" + System.currentTimeMillis() + ".png";
            String savedPath = null;
            boolean wantsSave = "save".equals(action) || "save_and_share".equals(action);
            boolean wantsShare = "share".equals(action) || "save_and_share".equals(action);
            if (wantsSave) {
                savedPath = saveToPictures(activity, bitmap, fileName);
            }
            if (wantsShare) {
                File shareFile = writeCachePng(activity, bitmap, fileName);
                savedPath = savedPath != null ? savedPath : shareFile.getAbsolutePath();
                launchShare(activity, shareFile);
            }
            bitmap.recycle();
            return replyJson(true, label, savedPath, null);
        } catch (Exception e) {
            return replyJson(false, label, null, e.getMessage() == null ? "screenshot_failed" : e.getMessage());
        } finally {
            // Only remove temporary capture files verified to live inside app storage.
            if (owned) {
                //noinspection ResultOfMethodCallIgnored
                rgbaFile.delete();
            }
        }
    }

    static boolean isUnderDir(File candidate, File baseDir) throws IOException {
        if (baseDir == null) return false;
        String base = baseDir.getCanonicalPath() + File.separator;
        String target = candidate.getCanonicalPath();
        return target.startsWith(base);
    }

    static String sanitizeLabel(String label) {
        StringBuilder sb = new StringBuilder();
        int limit = Math.min(label.length(), 64);
        for (int i = 0; i < limit; i++) {
            char c = label.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '-' || c == '_') {
                sb.append(c);
            } else if (sb.length() > 0 && sb.charAt(sb.length() - 1) != '_') {
                sb.append('_');
            }
        }
        String out = sb.toString();
        while (out.startsWith("_")) out = out.substring(1);
        while (out.endsWith("_")) out = out.substring(0, out.length() - 1);
        return out.isEmpty() ? "capture" : out;
    }

    private static byte[] readExact(File file, int expected) throws IOException {
        byte[] buf = new byte[expected];
        try (FileInputStream in = new FileInputStream(file)) {
            int offset = 0;
            while (offset < expected) {
                int read = in.read(buf, offset, expected - offset);
                if (read < 0) throw new IOException("truncated_capture");
                offset += read;
            }
        }
        return buf;
    }

    private static String saveToPictures(Activity activity, Bitmap bitmap, String fileName) throws IOException {
        if (Build.VERSION.SDK_INT >= 29) {
            ContentResolver resolver = activity.getContentResolver();
            ContentValues values = new ContentValues();
            values.put(MediaStore.Images.Media.DISPLAY_NAME, fileName);
            values.put(MediaStore.Images.Media.MIME_TYPE, "image/png");
            values.put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/MindPalace");
            values.put(MediaStore.Images.Media.IS_PENDING, 1);
            Uri uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
            if (uri == null) throw new IOException("mediastore_insert_failed");
            try (OutputStream out = resolver.openOutputStream(uri)) {
                if (out == null || !bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)) {
                    throw new IOException("png_compress_failed");
                }
            }
            ContentValues done = new ContentValues();
            done.put(MediaStore.Images.Media.IS_PENDING, 0);
            resolver.update(uri, done, null, null);
            return uri.toString();
        }
        File dir = activity.getExternalFilesDir(Environment.DIRECTORY_PICTURES);
        if (dir == null) dir = new File(activity.getFilesDir(), "screenshots");
        if (!dir.exists() && !dir.mkdirs()) throw new IOException("mkdir_pictures_failed");
        File outFile = new File(dir, fileName);
        try (FileOutputStream out = new FileOutputStream(outFile)) {
            if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)) {
                throw new IOException("png_compress_failed");
            }
        }
        return outFile.getAbsolutePath();
    }

    private static File writeCachePng(Activity activity, Bitmap bitmap, String fileName) throws IOException {
        File dir = new File(activity.getCacheDir(), "screenshots");
        if (!dir.exists() && !dir.mkdirs()) throw new IOException("mkdir_cache_failed");
        File outFile = new File(dir, fileName);
        try (FileOutputStream out = new FileOutputStream(outFile)) {
            if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)) {
                throw new IOException("png_compress_failed");
            }
        }
        return outFile;
    }

    private static void launchShare(Activity activity, File shareFile) {
        activity.runOnUiThread(() -> {
            if (activity.isFinishing() || activity.isDestroyed()) return;
            Uri uri = FileProvider.getUriForFile(
                    activity,
                    activity.getPackageName() + ".fileprovider",
                    shareFile);
            Intent intent = new Intent(Intent.ACTION_SEND);
            intent.setType("image/png");
            intent.putExtra(Intent.EXTRA_STREAM, uri);
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            activity.startActivity(Intent.createChooser(intent, "Share screenshot"));
        });
    }

    static String replyJson(boolean ok, String label, String path, String error) {
        JSONObject obj = new JSONObject();
        try {
            obj.put("ok", ok);
            obj.put("label", label);
            if (path != null) obj.put("path", path);
            if (error != null) obj.put("error", error);
        } catch (JSONException ignored) {
            return "{\"ok\":false,\"label\":\"\",\"error\":\"json_error\"}";
        }
        return obj.toString();
    }
}
