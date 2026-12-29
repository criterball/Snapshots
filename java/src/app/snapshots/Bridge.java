package app.snapshots;

import android.Manifest;
import android.app.Activity;
import android.app.WallpaperManager;
import android.app.admin.DevicePolicyManager;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapRegionDecoder;
import android.graphics.ImageDecoder;
import android.graphics.Matrix;
import android.graphics.SurfaceTexture;
import android.media.ExifInterface;
import android.media.MediaMetadataRetriever;
import android.media.MediaPlayer;
import android.media.MediaScannerConnection;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.Settings;
import android.util.Size;
import android.view.Surface;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.TimeZone;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * Snapshots' Android side, called from Rust over JNI. Everything here is plain framework code: the
 * MediaStore index, the system's cached thumbnails, full-size decoding, file operations, the
 * hardware video player (MediaPlayer into a SurfaceTexture that Rust draws), and window flags.
 */
public final class Bridge {
    static Activity act;
    /** Counts Main.onResume; Rust compares it to see the app came back. */
    public static volatile int resumes;
    static final java.util.Set<Video> live = java.util.Collections.synchronizedSet(
            java.util.Collections.newSetFromMap(new java.util.WeakHashMap<>()));

    /** The app left the screen: no video keeps playing behind it. */
    static void pauseAll() {
        synchronized (live) {
            for (Video v : live) v.pause();
        }
    }

    public static void init(Activity a) {
        act = a;
    }

    // ---------------------------------------------------------------- permission

    /** True when Snapshots may read and change photos and videos without asking per file. */
    public static boolean hasAccess() {
        if (Build.VERSION.SDK_INT >= 30) return Environment.isExternalStorageManager();
        return act.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED;
    }

    /** Opens Android's page for "All files access" (11+), or the permission prompt (10). */
    public static void askAccess() {
        act.runOnUiThread(() -> {
            try {
                if (Build.VERSION.SDK_INT >= 30) {
                    Intent i = new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                            Uri.parse("package:" + act.getPackageName()));
                    act.startActivity(i);
                } else {
                    act.requestPermissions(new String[] {
                            Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE }, 1);
                }
            } catch (Throwable t) {
                try {
                    act.startActivity(new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION));
                } catch (Throwable ignored) {
                }
            }
        });
    }

    // ---------------------------------------------------------------- index

    /**
     * Every photo and video MediaStore knows, one per line, tab separated:
     * id, video(0/1), path, local time taken (ms), width, height, orientation, duration (ms), size, mime.
     * Times are local wall-clock (the time zone at that moment added), so Rust can find years and months.
     */
    public static String query() {
        StringBuilder sb = new StringBuilder(1 << 20);
        TimeZone tz = TimeZone.getDefault();
        Uri files = MediaStore.Files.getContentUri("external");
        String[] cols = {
                MediaStore.Files.FileColumns._ID,
                MediaStore.Files.FileColumns.MEDIA_TYPE,
                MediaStore.Files.FileColumns.DATA,
                MediaStore.MediaColumns.DATE_TAKEN,
                MediaStore.Files.FileColumns.DATE_MODIFIED,
                MediaStore.Files.FileColumns.WIDTH,
                MediaStore.Files.FileColumns.HEIGHT,
                MediaStore.MediaColumns.ORIENTATION,
                MediaStore.MediaColumns.DURATION,
                MediaStore.Files.FileColumns.SIZE,
                MediaStore.Files.FileColumns.MIME_TYPE,
        };
        String sel = MediaStore.Files.FileColumns.MEDIA_TYPE + " IN (1,3)";
        try (Cursor c = act.getContentResolver().query(files, cols, sel, null, null)) {
            if (c == null) return "";
            while (c.moveToNext()) {
                String path = c.getString(2);
                if (path == null) continue;
                long taken = c.isNull(3) ? 0 : c.getLong(3);
                if (taken <= 0) taken = c.getLong(4) * 1000L;
                taken += tz.getOffset(taken);
                sb.append(c.getLong(0)).append('\t')
                        .append(c.getInt(1) == 3 ? 1 : 0).append('\t')
                        .append(path.replace('\t', ' ').replace('\n', ' ')).append('\t')
                        .append(taken).append('\t')
                        .append(c.getInt(5)).append('\t')
                        .append(c.getInt(6)).append('\t')
                        .append(c.isNull(7) ? 0 : c.getInt(7)).append('\t')
                        .append(c.isNull(8) ? 0 : c.getLong(8)).append('\t')
                        .append(c.getLong(9)).append('\t')
                        .append(c.getString(10) == null ? "" : c.getString(10)).append('\n');
            }
        } catch (Throwable t) {
            return "ERROR\t" + t;
        }
        return sb.toString();
    }

    static Uri uri(long id, boolean video) {
        return ContentUris.withAppendedId(video ? MediaStore.Video.Media.EXTERNAL_CONTENT_URI
                : MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id);
    }

    // ---------------------------------------------------------------- pictures

    /** Pixels for Rust: 8 bytes (width, height, big-endian) then RGBA. Null on failure. */
    static byte[] pixels(Bitmap b) {
        if (b == null) return null;
        if (b.getConfig() != Bitmap.Config.ARGB_8888) {
            Bitmap c = b.copy(Bitmap.Config.ARGB_8888, false);
            b.recycle();
            if (c == null) return null;
            b = c;
        }
        int w = b.getWidth(), h = b.getHeight();
        ByteBuffer buf = ByteBuffer.allocate(8 + w * h * 4);
        buf.putInt(w).putInt(h);
        b.copyPixelsToBuffer(buf);
        b.recycle();
        return buf.array();
    }

    /** The system's cached thumbnail (fast: MediaStore keeps them on disk), longest side about [size]. */
    public static byte[] thumb(long id, boolean video, int size) {
        try {
            return pixels(act.getContentResolver().loadThumbnail(uri(id, video), new Size(size, size), null));
        } catch (Throwable t) {
            return null;
        }
    }

    /**
     * A photo decoded to fit [maxW] x [maxH] (never larger than the original), turned upright; for a
     * video, a frame near the start at that size.
     */
    public static byte[] full(String path, boolean video, int maxW, int maxH) {
        try {
            if (video) {
                MediaMetadataRetriever r = new MediaMetadataRetriever();
                try {
                    r.setDataSource(path);
                    Bitmap b = r.getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, maxW, maxH);
                    return pixels(b);
                } finally {
                    r.release();
                }
            }
            ImageDecoder.Source src = ImageDecoder.createSource(new File(path));
            Bitmap b = ImageDecoder.decodeBitmap(src, (decoder, info, s) -> {
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                decoder.setMemorySizePolicy(ImageDecoder.MEMORY_POLICY_LOW_RAM);
                int w = info.getSize().getWidth(), h = info.getSize().getHeight();
                double k = Math.min(1.0, Math.min(maxW / (double) w, maxH / (double) h));
                if (k < 1.0) decoder.setTargetSize(Math.max(1, (int) Math.round(w * k)), Math.max(1, (int) Math.round(h * k)));
            });
            return pixels(b);
        } catch (Throwable t) {
            return null;
        }
    }

    // ---------------------------------------------------------------- file operations

    /** Tells MediaStore about changed paths (new files appear, missing ones are removed); waits up to 10 s. */
    static void scan(String... paths) {
        CountDownLatch done = new CountDownLatch(paths.length);
        MediaScannerConnection.scanFile(act, paths, null, (p, u) -> done.countDown());
        try {
            done.await(10, TimeUnit.SECONDS);
        } catch (InterruptedException ignored) {
        }
    }

    /** Self-test: tells MediaStore about one file (new, changed or gone). */
    public static void scanPath(String path) {
        scan(path);
    }

    /** Permanent delete: the file and its MediaStore entry. Returns "" or an error message. */
    public static String delete(long id, boolean video, String path) {
        try {
            File f = new File(path);
            boolean gone = !f.exists() || f.delete();
            try {
                act.getContentResolver().delete(uri(id, video), null, null);
            } catch (Throwable ignored) {
            }
            if (!gone && f.exists()) return "Couldn't delete " + f.getName();
            if (gone) scan(path);
            return "";
        } catch (Throwable t) {
            return t.toString();
        }
    }

    /** Renames or moves a file to [to] (full path; the folder is made if needed). "" or an error. */
    public static String move(String from, String to) {
        try {
            File a = new File(from), b = new File(to);
            if (b.exists()) return b.getName() + " is already there";
            File dir = b.getParentFile();
            if (dir != null && !dir.isDirectory() && !dir.mkdirs()) return "Couldn't make the folder " + dir;
            long mod = a.lastModified();
            if (!a.renameTo(b)) {
                // Another storage volume: copy, then remove the original.
                String e = copyFile(a, b);
                if (!e.isEmpty()) return e;
                if (!a.delete()) return "Copied, but couldn't remove the original";
            }
            b.setLastModified(mod);
            scan(from, to);
            return "";
        } catch (Throwable t) {
            return t.toString();
        }
    }

    /** Copies a file to [to] (full path), keeping its modified time. "" or an error. */
    public static String copy(String from, String to) {
        try {
            File a = new File(from), b = new File(to);
            if (b.exists()) return b.getName() + " is already there";
            File dir = b.getParentFile();
            if (dir != null && !dir.isDirectory() && !dir.mkdirs()) return "Couldn't make the folder " + dir;
            String e = copyFile(a, b);
            if (!e.isEmpty()) return e;
            scan(to);
            return "";
        } catch (Throwable t) {
            return t.toString();
        }
    }

    static String copyFile(File a, File b) {
        try (InputStream in = new FileInputStream(a); OutputStream out = new FileOutputStream(b)) {
            byte[] buf = new byte[1 << 18];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            out.flush();
        } catch (Throwable t) {
            b.delete();
            return "Copy failed: " + t.getMessage();
        }
        b.setLastModified(a.lastModified());
        return "";
    }

    /** Makes a folder (with parents). "" or an error. */
    public static String mkdir(String path) {
        File d = new File(path);
        return d.isDirectory() || d.mkdirs() ? "" : "Couldn't make " + path;
    }

    /**
     * Turns a photo a quarter turn ([clockwise]). JPEG, PNG and WebP: only the orientation tag
     * changes (lossless). Others aren't touched. "" or an error.
     */
    public static String rotate(String path, boolean clockwise) {
        try {
            File f = new File(path);
            long was = f.lastModified();
            ExifInterface x = new ExifInterface(path);
            int o = x.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
            int[] cw = { 1, 6, 3, 8 }; // normal, 90, 180, 270 clockwise
            int at = 0;
            for (int i = 0; i < 4; i++) if (cw[i] == o) at = i;
            if (o == 2 || o == 4 || o == 5 || o == 7) return "This photo is mirrored; rotating it isn't supported";
            int next = cw[(at + (clockwise ? 1 : 3)) % 4];
            x.setAttribute(ExifInterface.TAG_ORIENTATION, Integer.toString(next));
            x.saveAttributes();
            // The modified time must move on by at least a second: the scanner skips a file whose
            // size and time (in seconds) look unchanged, as with two quick turns. It then reads the
            // new orientation and makes a new thumbnail.
            f.setLastModified(Math.max(System.currentTimeMillis(), was + 1000));
            scan(path);
            return "";
        } catch (Throwable t) {
            return "This kind of file can't be rotated";
        }
    }

    /** Tags carried from the original to a changed picture (sizes are set fresh). */
    static final String[] KEEP_TAGS = {
        ExifInterface.TAG_ORIENTATION,
        ExifInterface.TAG_DATETIME, ExifInterface.TAG_DATETIME_ORIGINAL, ExifInterface.TAG_DATETIME_DIGITIZED,
        ExifInterface.TAG_OFFSET_TIME, ExifInterface.TAG_OFFSET_TIME_ORIGINAL, ExifInterface.TAG_OFFSET_TIME_DIGITIZED,
        ExifInterface.TAG_SUBSEC_TIME, ExifInterface.TAG_SUBSEC_TIME_ORIGINAL, ExifInterface.TAG_SUBSEC_TIME_DIGITIZED,
        ExifInterface.TAG_MAKE, ExifInterface.TAG_MODEL, ExifInterface.TAG_SOFTWARE, ExifInterface.TAG_ARTIST,
        ExifInterface.TAG_COPYRIGHT, ExifInterface.TAG_IMAGE_DESCRIPTION, ExifInterface.TAG_USER_COMMENT,
        ExifInterface.TAG_EXPOSURE_TIME, ExifInterface.TAG_F_NUMBER, ExifInterface.TAG_ISO_SPEED_RATINGS,
        ExifInterface.TAG_FOCAL_LENGTH, ExifInterface.TAG_FOCAL_LENGTH_IN_35MM_FILM, ExifInterface.TAG_FLASH,
        ExifInterface.TAG_WHITE_BALANCE, ExifInterface.TAG_EXPOSURE_PROGRAM, ExifInterface.TAG_EXPOSURE_BIAS_VALUE,
        ExifInterface.TAG_METERING_MODE, "LensMake", "LensModel",
        ExifInterface.TAG_GPS_LATITUDE, ExifInterface.TAG_GPS_LATITUDE_REF, ExifInterface.TAG_GPS_LONGITUDE,
        ExifInterface.TAG_GPS_LONGITUDE_REF, ExifInterface.TAG_GPS_ALTITUDE, ExifInterface.TAG_GPS_ALTITUDE_REF,
        ExifInterface.TAG_GPS_TIMESTAMP, ExifInterface.TAG_GPS_DATESTAMP, ExifInterface.TAG_GPS_PROCESSING_METHOD,
    };

    /**
     * Crops a photo to the part [l, t, r, b] (0..1 of the picture as shown, upright) and writes it
     * to [dst]: the same path replaces the original (written beside it first, then swapped in);
     * another path makes a new file. The pixels stay as stored and the orientation tag is kept, so
     * nothing is turned and no second copy of the picture is needed in memory. Date taken, camera
     * and place tags are carried over. JPEG and WebP are saved at quality 95, PNG losslessly.
     * "" or an error.
     */
    public static String crop(String src, String dst, float l, float t, float r, float b) {
        File in = new File(src), out = new File(dst);
        boolean replace = src.equals(dst);
        String name = out.getName();
        int dot = name.lastIndexOf('.');
        String ext = dot > 0 ? name.substring(dot + 1).toLowerCase() : "";
        File tmp = replace ? new File(in.getParentFile(), "." + name.substring(0, Math.max(dot, 0)) + ".changing." + ext) : out;
        Bitmap bm = null;
        try {
            if (!replace && out.exists()) return name + " is already there";
            int o = ExifInterface.ORIENTATION_NORMAL;
            try {
                o = new ExifInterface(src).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
            } catch (Throwable ignored) {
            }
            if (o == 2 || o == 4 || o == 5 || o == 7) return "This photo is mirrored; cropping it isn't supported";
            BitmapFactory.Options bo = new BitmapFactory.Options();
            bo.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(src, bo);
            int W = bo.outWidth, H = bo.outHeight;
            if (W <= 0 || H <= 0) return "This picture can't be read";
            // Upright (as shown) -> stored: 6 = stored turned a quarter left, 8 = a quarter right.
            float u0, v0, u1, v1;
            if (o == 6) { u0 = t; u1 = b; v0 = 1 - r; v1 = 1 - l; }
            else if (o == 8) { u0 = 1 - b; u1 = 1 - t; v0 = l; v1 = r; }
            else if (o == 3) { u0 = 1 - r; u1 = 1 - l; v0 = 1 - b; v1 = 1 - t; }
            else { u0 = l; u1 = r; v0 = t; v1 = b; }
            android.graphics.Rect rr = new android.graphics.Rect(
                Math.max(0, Math.round(u0 * W)), Math.max(0, Math.round(v0 * H)),
                Math.min(W, Math.round(u1 * W)), Math.min(H, Math.round(v1 * H)));
            if (rr.width() < 2 || rr.height() < 2) return "The cropped part is too small";
            try {
                BitmapRegionDecoder d = BitmapRegionDecoder.newInstance(src, false);
                try {
                    bm = d.decodeRegion(rr, null);
                } finally {
                    d.recycle();
                }
            } catch (OutOfMemoryError e) {
                return "This picture is too big to crop on this device";
            } catch (Throwable e) {
                bm = null;
            }
            if (bm == null) {
                // Kinds the region decoder can't read: decode the whole picture, then cut.
                Bitmap all = BitmapFactory.decodeFile(src);
                if (all == null) return "This kind of picture can't be cropped";
                bm = Bitmap.createBitmap(all, rr.left, rr.top, rr.width(), rr.height());
                if (bm != all) all.recycle();
            }
            Bitmap done = bm;
            bm = null;
            return write(done, in, out, tmp, ext, o);
        } catch (Throwable e) {
            if (bm != null) bm.recycle();
            tmp.delete();
            return "Cropping failed: " + e.getMessage();
        }
    }

    /**
     * Changes the colours of a photo by [m] (three rows of red, green, blue in and an offset) and
     * writes it to [dst], with the same rules as crop(): the same path replaces the original.
     * JPEG, PNG and WebP keep their pixels as stored, with the orientation tag; other kinds (HEIC)
     * are read upright and saved as an upright JPEG. "" or an error.
     */
    public static String adjust(String src, String dst, float[] m) {
        File in = new File(src), out = new File(dst);
        boolean replace = src.equals(dst);
        String name = out.getName();
        int dot = name.lastIndexOf('.');
        String ext = dot > 0 ? name.substring(dot + 1).toLowerCase() : "";
        File tmp = replace ? new File(in.getParentFile(), "." + name.substring(0, Math.max(dot, 0)) + ".changing." + ext) : out;
        if (!replace && out.exists()) return name + " is already there";
        Bitmap bm = null;
        try {
            BitmapFactory.Options bo = new BitmapFactory.Options();
            bo.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(src, bo);
            String mime = String.valueOf(bo.outMimeType);
            int o = ExifInterface.ORIENTATION_NORMAL;
            // The preview is sRGB, so the picture is changed in sRGB too.
            android.graphics.ColorSpace srgb = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB);
            if (mime.equals("image/jpeg") || mime.equals("image/png") || mime.equals("image/webp")) {
                try {
                    o = new ExifInterface(src).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
                } catch (Throwable ignored) {
                }
                bo = new BitmapFactory.Options();
                bo.inMutable = true;
                bo.inPreferredConfig = Bitmap.Config.ARGB_8888;
                bo.inPreferredColorSpace = srgb;
                bm = BitmapFactory.decodeFile(src, bo);
            } else {
                bm = ImageDecoder.decodeBitmap(ImageDecoder.createSource(in), (d, info, s) -> {
                    d.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                    d.setMutableRequired(true);
                    d.setTargetColorSpace(srgb);
                });
            }
            if (bm == null) return "This kind of picture can't be adjusted";
            // An HDR photo's brightness map belongs to the old colours: leave it out.
            if (Build.VERSION.SDK_INT >= 34) bm.setGainmap(null);
            int w = bm.getWidth(), h = bm.getHeight(), step = 64;
            int[] px = new int[w * Math.min(step, h)];
            for (int y = 0; y < h; y += step) {
                int n = Math.min(step, h - y);
                bm.getPixels(px, 0, w, 0, y, w, n);
                for (int i = 0; i < w * n; i++) {
                    int c = px[i];
                    float r = (c >> 16) & 255, g = (c >> 8) & 255, b = c & 255;
                    px[i] = (c & 0xff000000)
                        | level(m[0] * r + m[1] * g + m[2] * b + m[3]) << 16
                        | level(m[4] * r + m[5] * g + m[6] * b + m[7]) << 8
                        | level(m[8] * r + m[9] * g + m[10] * b + m[11]);
                }
                bm.setPixels(px, 0, w, 0, y, w, n);
            }
            Bitmap done = bm;
            bm = null;
            return write(done, in, out, tmp, ext, o);
        } catch (OutOfMemoryError e) {
            if (bm != null) bm.recycle();
            tmp.delete();
            return "This picture is too big to adjust on this device";
        } catch (Throwable e) {
            if (bm != null) bm.recycle();
            tmp.delete();
            return "Adjusting failed: " + e.getMessage();
        }
    }

    static int level(float v) {
        return v <= 0 ? 0 : v >= 255 ? 255 : (int) (v + 0.5f);
    }

    /**
     * Writes a changed picture (and recycles it): to [tmp] first, read back and checked, tags
     * copied, then swapped in over the original when [out] is [in]. [o]: the orientation tag the
     * pixels need. "" or an error; on an error the original is unchanged and [tmp] is gone.
     */
    static String write(Bitmap bm, File in, File out, File tmp, String ext, int o) throws Exception {
        int ow = bm.getWidth(), oh = bm.getHeight();
        try {
            Bitmap.CompressFormat fmt;
            if (ext.equals("png")) fmt = Bitmap.CompressFormat.PNG;
            else if (ext.equals("webp")) fmt = Build.VERSION.SDK_INT >= 30 ? Bitmap.CompressFormat.WEBP_LOSSY : Bitmap.CompressFormat.WEBP;
            else fmt = Bitmap.CompressFormat.JPEG;
            File dir = tmp.getParentFile();
            if (dir != null && !dir.isDirectory() && !dir.mkdirs()) return "Couldn't make the folder " + dir;
            try (OutputStream os = new FileOutputStream(tmp)) {
                if (!bm.compress(fmt, 95, os)) throw new java.io.IOException("the picture couldn't be written");
                os.flush();
            }
        } finally {
            bm.recycle();
        }
        // Read it back before anything else happens: right size, or nothing changes.
        BitmapFactory.Options chk = new BitmapFactory.Options();
        chk.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(tmp.getPath(), chk);
        if (chk.outWidth != ow || chk.outHeight != oh) {
            tmp.delete();
            return "The new picture didn't check out; nothing was changed";
        }
        copyTags(in.getPath(), tmp.getPath(), ow, oh, o);
        if (o != ExifInterface.ORIENTATION_NORMAL && o != ExifInterface.ORIENTATION_UNDEFINED) {
            // Without its tag the picture would lie on its side.
            int got = new ExifInterface(tmp.getPath()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 0);
            if (got != o) {
                tmp.delete();
                return "This turned picture can't be saved on this device; nothing was changed";
            }
        }
        long mod = in.lastModified();
        if (in.getPath().equals(out.getPath())) {
            // rename() swaps the new file in over the original in one step.
            if (!tmp.renameTo(in)) {
                tmp.delete();
                return "Couldn't replace the original; it is unchanged";
            }
            // A second on, so the scanner sees the change and makes a new thumbnail.
            in.setLastModified(mod + 1000);
        } else {
            out.setLastModified(mod);
        }
        scan(out.getPath());
        return "";
    }

    static void copyTags(String from, String to, int w, int h, int o) {
        try {
            ExifInterface a = new ExifInterface(from);
            ExifInterface z = new ExifInterface(to);
            for (String tag : KEEP_TAGS) {
                String v = a.getAttribute(tag);
                if (v != null) z.setAttribute(tag, v);
            }
            z.setAttribute(ExifInterface.TAG_ORIENTATION, Integer.toString(o));
            z.setAttribute(ExifInterface.TAG_PIXEL_X_DIMENSION, Integer.toString(w));
            z.setAttribute(ExifInterface.TAG_PIXEL_Y_DIMENSION, Integer.toString(h));
            z.saveAttributes();
        } catch (Throwable ignored) {
            // PNG / WebP on older Android: no tags, the picture itself is fine.
        }
    }

    /** Android's share sheet for these items. */
    public static void share(long[] ids, boolean[] video) {
        act.runOnUiThread(() -> {
            try {
                ArrayList<Uri> uris = new ArrayList<>();
                boolean anyVideo = false, anyPhoto = false;
                for (int i = 0; i < ids.length; i++) {
                    uris.add(uri(ids[i], video[i]));
                    if (video[i]) anyVideo = true; else anyPhoto = true;
                }
                String type = anyVideo && anyPhoto ? "*/*" : anyVideo ? "video/*" : "image/*";
                Intent i;
                if (uris.size() == 1) {
                    i = new Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris.get(0));
                } else {
                    i = new Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
                }
                i.setType(type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                act.startActivity(Intent.createChooser(i, null));
            } catch (Throwable ignored) {
            }
        });
    }

    // ---------------------------------------------------------------- window

    /** Local wall-clock time in ms (for the photo frame clock and its "turn off at" time). */
    public static long localNow() {
        long t = System.currentTimeMillis();
        return t + TimeZone.getDefault().getOffset(t);
    }

    /** Android's own "set as wallpaper" screen for this photo (crop, home / lock screen). */
    public static void setWallpaper(long id) {
        act.runOnUiThread(() -> {
            Uri u = uri(id, false);
            try {
                Intent i = WallpaperManager.getInstance(act).getCropAndSetWallpaperIntent(u);
                i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                act.startActivity(i);
            } catch (Throwable t) {
                try {
                    Intent i = new Intent(Intent.ACTION_ATTACH_DATA).setDataAndType(u, "image/*");
                    i.putExtra("mimeType", "image/*").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    act.startActivity(Intent.createChooser(i, "Set as"));
                } catch (Throwable ignored) {
                }
            }
        });
    }

    // ---------------------------------------------------------------- screen off (optional)

    static ComponentName admin() {
        return new ComponentName(act, Admin.class);
    }

    static DevicePolicyManager dpm() {
        return (DevicePolicyManager) act.getSystemService(Activity.DEVICE_POLICY_SERVICE);
    }

    /** May Snapshots turn the screen off? (The user allowed screen locking.) */
    public static boolean canLock() {
        try {
            return dpm().isAdminActive(admin());
        } catch (Throwable t) {
            return false;
        }
    }

    /** Android's page to allow screen locking, with our reason. */
    public static void askLock() {
        act.runOnUiThread(() -> {
            try {
                Intent i = new Intent(DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN);
                i.putExtra(DevicePolicyManager.EXTRA_DEVICE_ADMIN, admin());
                i.putExtra(DevicePolicyManager.EXTRA_ADD_EXPLANATION,
                    "Lets the Snapshots photo frame turn the screen off when its timer ends. It can only lock the screen.");
                act.startActivity(i);
            } catch (Throwable ignored) {
            }
        });
    }

    /** Takes the permission away again (needed before Snapshots can be uninstalled). */
    public static void removeLock() {
        try {
            dpm().removeActiveAdmin(admin());
        } catch (Throwable ignored) {
        }
    }

    /** Turns the screen off now, like the power button. */
    public static boolean lockNow() {
        try {
            if (!canLock()) return false;
            dpm().lockNow();
            return true;
        } catch (Throwable t) {
            return false;
        }
    }

    /** Closes the window and its task: the process exits straight after. */
    public static void closeWindow() {
        act.runOnUiThread(() -> {
            try {
                act.finishAndRemoveTask();
            } catch (Throwable ignored) {
            }
        });
    }

    /** Keeps the screen on (slideshow, playing video) or lets it sleep again. */
    public static void keepScreenOn(boolean on) {
        act.runOnUiThread(() -> {
            Window w = act.getWindow();
            if (on) w.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else w.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    /**
     * Test driver only: shows Snapshots above the lock screen and wakes the display while a test
     * runs (the device stays locked; nothing else is reachable). Turned off when the test ends.
     */
    public static void testOnTop(boolean on) {
        act.runOnUiThread(() -> {
            act.setShowWhenLocked(on);
            act.setTurnScreenOn(on);
            Window w = act.getWindow();
            if (on) w.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else w.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    /** Hides the status and navigation bars (full screen) or shows them again. */
    @SuppressWarnings("deprecation")
    public static void fullScreen(boolean on) {
        act.runOnUiThread(() -> {
            Window w = act.getWindow();
            View d = w.getDecorView();
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController c = d.getWindowInsetsController();
                if (c == null) return;
                if (on) {
                    c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    c.hide(WindowInsets.Type.systemBars());
                } else {
                    c.show(WindowInsets.Type.systemBars());
                }
            } else {
                d.setSystemUiVisibility(on ? (View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_STABLE) : 0);
            }
        });
    }

    // ---------------------------------------------------------------- video

    /**
     * One video: MediaPlayer (hardware decoding) drawing into a SurfaceTexture on Rust's OpenGL
     * texture. Made, updated and released on the GL thread.
     */
    public static final class Video {
        final SurfaceTexture st;
        final Surface surface;
        final MediaPlayer mp = new MediaPlayer();
        volatile boolean frame, prepared, ended, failed, started;
        volatile int vw, vh;
        final float[] m = new float[16];

        public Video(int tex, String path, boolean muted, boolean loop, boolean autoplay) {
            live.add(this);
            st = new SurfaceTexture(tex);
            st.setOnFrameAvailableListener(t -> frame = true);
            surface = new Surface(st);
            try {
                mp.setSurface(surface);
                mp.setDataSource(path);
                mp.setLooping(loop);
                if (muted) mp.setVolume(0f, 0f);
                mp.setOnVideoSizeChangedListener((p, w, h) -> { vw = w; vh = h; });
                mp.setOnPreparedListener(p -> {
                    prepared = true;
                    if (autoplay) { p.start(); started = true; }
                });
                mp.setOnCompletionListener(p -> ended = true);
                mp.setOnErrorListener((p, what, extra) -> { failed = true; return true; });
                mp.prepareAsync();
            } catch (Throwable t) {
                failed = true;
            }
        }

        /** Latches a new frame into the texture; true if there was one. GL thread only. */
        public boolean update() {
            if (!frame) return false;
            frame = false;
            try {
                st.updateTexImage();
                st.getTransformMatrix(m);
            } catch (Throwable t) {
                return false;
            }
            return true;
        }

        public float[] matrix() { return m; }

        /** [state flags, position ms, duration ms, width, height]: flags 1 prepared, 2 playing, 4 ended, 8 failed. */
        public long[] state() {
            long flags = (prepared ? 1 : 0) | (ended ? 4 : 0) | (failed ? 8 : 0);
            long pos = 0, dur = 0;
            if (prepared && !failed) {
                try {
                    if (mp.isPlaying()) flags |= 2;
                    pos = mp.getCurrentPosition();
                    dur = mp.getDuration();
                } catch (Throwable ignored) {
                }
            }
            return new long[] { flags, pos, dur, vw, vh };
        }

        public void play() {
            if (!prepared || failed) return;
            try {
                if (ended) { mp.seekTo(0); ended = false; }
                mp.start();
                started = true;
            } catch (Throwable ignored) {
            }
        }

        public void pause() {
            try { if (prepared) mp.pause(); } catch (Throwable ignored) {}
        }

        public void seek(long ms) {
            try {
                if (!prepared) return;
                ended = false;
                if (Build.VERSION.SDK_INT >= 26) mp.seekTo(ms, MediaPlayer.SEEK_CLOSEST_SYNC);
                else mp.seekTo((int) ms);
            } catch (Throwable ignored) {
            }
        }

        public void mute(boolean m) {
            try { mp.setVolume(m ? 0f : 1f, m ? 0f : 1f); } catch (Throwable ignored) {}
        }

        public void release() {
            live.remove(this);
            try { mp.reset(); } catch (Throwable ignored) {}
            try { mp.release(); } catch (Throwable ignored) {}
            try { surface.release(); } catch (Throwable ignored) {}
            try { st.release(); } catch (Throwable ignored) {}
        }
    }
}
