package org.opencadstudio.app;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.HashMap;
import java.util.Map;

/**
 * NativeActivity plus what native code cannot do alone: the result of the
 * system file picker comes back to an activity, and links open through an
 * intent. Native code calls these over JNI.
 *
 * The app reads and writes files by path, so a picked or created document is
 * a copy in the cache; once the app writes that copy, it is written back to
 * the document (#5031).
 */
public class OcsActivity extends NativeActivity {
    private static final int PICK = 1;
    private static final int CREATE = 2;

    /** The picked file's copy, "" when cancelled, null while undecided. */
    private static volatile String picked;

    /** Show the system picker; the answer comes from takePicked(). */
    public void pickFile() {
        picked = null;
        final Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        // Write too, so that saving the drawing updates the document.
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        ask(intent, PICK);
    }

    /**
     * Show the system's "save as" picker with {@code name} filled in; the
     * answer comes from takePicked(): the path the app writes to.
     */
    public void createFile(String name) {
        picked = null;
        final Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("application/octet-stream");
        intent.putExtra(Intent.EXTRA_TITLE, name);
        ask(intent, CREATE);
    }

    private void ask(final Intent intent, final int request) {
        runOnUiThread(new Runnable() {
            public void run() {
                try {
                    startActivityForResult(intent, request);
                } catch (Exception e) {
                    picked = "";
                }
            }
        });
    }

    /** The picker's answer once, then null again. */
    public static String takePicked() {
        String answer = picked;
        if (answer != null) {
            picked = null;
        }
        return answer;
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request != PICK && request != CREATE) {
            super.onActivityResult(request, result, data);
            return;
        }
        final Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            picked = "";
            return;
        }
        if (request == CREATE) {
            // The app writes the new file; the watch copies it over.
            File dir = new File(getCacheDir(), "saved");
            dir.mkdirs();
            File out = new File(dir, displayName(uri));
            out.delete();
            watch(out, uri);
            picked = out.getPath();
            return;
        }
        new Thread(new Runnable() {
            public void run() {
                picked = copy(uri);
            }
        }).start();
    }

    /** The document's name, without any folder. */
    private String displayName(Uri uri) {
        String name = "drawing";
        try (Cursor cursor = getContentResolver()
                .query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                name = new File(cursor.getString(0)).getName();
            }
        } catch (Exception e) {
            // Keep the fallback name.
        }
        return name;
    }

    /** Copy the document into the cache under its own name: the app opens files by path. */
    private String copy(Uri uri) {
        File dir = new File(getCacheDir(), "opened");
        dir.mkdirs();
        File out = new File(dir, displayName(uri));
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream copy = new FileOutputStream(out)) {
            pipe(in, copy);
        } catch (Exception e) {
            return "";
        }
        watch(out, uri);
        return out.getPath();
    }

    private static void pipe(InputStream in, OutputStream out) throws java.io.IOException {
        byte[] buffer = new byte[1 << 16];
        int read;
        while ((read = in.read(buffer)) > 0) {
            out.write(buffer, 0, read);
        }
    }

    /** The cache copies and the documents they stand for. */
    private static final Map<File, Uri> documents = new HashMap<>();
    /** Each copy's time and size as last written back (or as opened). */
    private static final Map<File, long[]> written = new HashMap<>();
    /** Each copy's time and size one look ago: a copy written back must hold still for a look. */
    private static final Map<File, long[]> seen = new HashMap<>();
    private static Thread watcher;

    private static long[] stamp(File file) {
        return new long[] {file.lastModified(), file.length()};
    }

    // ponytail: polls every copy once a second and writes back after it held
    // still for a look; a write that pauses longer is written back twice.
    // The list lives as long as the process: Save after a restart updates
    // only the copy (persisted URI permissions would carry it over).
    private void watch(File copy, Uri uri) {
        final android.content.ContentResolver resolver = getApplicationContext().getContentResolver();
        synchronized (documents) {
            documents.put(copy, uri);
            written.put(copy, stamp(copy));
            seen.remove(copy);
            if (watcher != null) {
                return;
            }
            watcher = new Thread(new Runnable() {
                public void run() {
                    while (true) {
                        try {
                            Thread.sleep(1000);
                        } catch (InterruptedException e) {
                            return;
                        }
                        synchronized (documents) {
                            for (Map.Entry<File, Uri> entry : new HashMap<>(documents).entrySet()) {
                                writeBack(resolver, entry.getKey(), entry.getValue());
                            }
                        }
                    }
                }
            });
            watcher.setDaemon(true);
            watcher.start();
        }
    }

    private static void writeBack(android.content.ContentResolver resolver, File copy, Uri uri) {
        if (!copy.exists()) {
            return;
        }
        long[] now = stamp(copy);
        long[] before = seen.put(copy, now);
        if (java.util.Arrays.equals(now, written.get(copy)) || !java.util.Arrays.equals(now, before)) {
            return;
        }
        try (InputStream in = new FileInputStream(copy);
                OutputStream out = resolver.openOutputStream(uri, "wt")) {
            pipe(in, out);
            written.put(copy, now);
        } catch (Exception e) {
            // A read-only document: the copy keeps the changes.
            Log.w("OCS", "could not write " + copy + " back: " + e);
            documents.remove(copy);
        }
    }

    /** Open a link in the app the system has for it. */
    public void view(String url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        } catch (Exception e) {
            // No app for it.
        }
    }
}
