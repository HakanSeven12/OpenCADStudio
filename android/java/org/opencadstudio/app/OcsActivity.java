package org.opencadstudio.app;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;
import android.widget.Toast;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.atomic.AtomicLong;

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
    /** Cache paths for drawings opened via ACTION_VIEW / ACTION_SEND intents. */
    private static final ConcurrentLinkedQueue<String> pendingOpens = new ConcurrentLinkedQueue<String>();
    /** Goes on from the clock, so a later run does not write over the copies of an earlier one. */
    private static final AtomicLong externalSeq = new AtomicLong(System.currentTimeMillis());

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (savedInstanceState == null) {
            handleIntent(getIntent());
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIntent(intent);
    }

    /** Next externally opened drawing's cache path, or null if none is waiting. */
    public static String takePendingOpen() {
        return pendingOpens.poll();
    }

    private void showToast(final String message) {
        runOnUiThread(new Runnable() {
            public void run() {
                Toast.makeText(OcsActivity.this, message, Toast.LENGTH_SHORT).show();
            }
        });
    }

    private void handleIntent(final Intent intent) {
        if (intent == null) {
            return;
        }
        if ((intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return;
        }
        String action = intent.getAction();
        final List<Uri> uris = new ArrayList<Uri>();
        final boolean writable;
        if (Intent.ACTION_VIEW.equals(action)) {
            Uri data = intent.getData();
            if (data != null) {
                uris.add(data);
            }
            // A file:// address has no permission behind it that the sender could grant.
            writable = data != null && "content".equals(data.getScheme())
                    && (intent.getFlags() & Intent.FLAG_GRANT_WRITE_URI_PERMISSION) != 0;
        } else if (Intent.ACTION_SEND.equals(action)) {
            @SuppressWarnings("deprecation")
            Uri stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream != null) {
                uris.add(stream);
            } else {
                ClipData clip = intent.getClipData();
                if (clip != null && clip.getItemCount() > 0 && clip.getItemAt(0).getUri() != null) {
                    uris.add(clip.getItemAt(0).getUri());
                }
            }
            writable = false;
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            @SuppressWarnings("deprecation")
            ArrayList<Uri> streams = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (streams != null && !streams.isEmpty()) {
                for (Uri u : streams) {
                    if (u != null) {
                        uris.add(u);
                    }
                }
            } else {
                ClipData clip = intent.getClipData();
                if (clip != null) {
                    for (int i = 0; i < clip.getItemCount(); i++) {
                        Uri u = clip.getItemAt(i).getUri();
                        if (u != null) {
                            uris.add(u);
                        }
                    }
                }
            }
            writable = false;
        } else {
            return;
        }
        if (uris.isEmpty()) {
            if (Intent.ACTION_SEND.equals(action) || Intent.ACTION_SEND_MULTIPLE.equals(action)) {
                showToast("Not a DWG/DXF drawing");
            }
            return;
        }
        final String mimeType = intent.getType();
        new Thread(new Runnable() {
            public void run() {
                for (Uri uri : uris) {
                    String path = copyExternal(uri, mimeType, writable);
                    if (!path.isEmpty()) {
                        pendingOpens.offer(path);
                    }
                }
            }
        }).start();
    }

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
        return displayName(uri, null);
    }

    /** The document's name, falling back to the URI segment and MIME extension. */
    private String displayName(Uri uri, String mimeType) {
        String name = null;
        try (Cursor cursor = getContentResolver()
                .query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                name = new File(cursor.getString(0)).getName();
            }
        } catch (Exception e) {
            // Fall through to URI path segment.
        }
        if (name == null || name.isEmpty() || ".".equals(name) || "..".equals(name)) {
            String segment = uri.getLastPathSegment();
            if (segment != null) {
                int colon = segment.lastIndexOf(':');
                if (colon >= 0) {
                    segment = segment.substring(colon + 1);
                }
                name = new File(segment).getName();
            }
        }
        if (name == null || name.isEmpty() || ".".equals(name) || "..".equals(name)) {
            name = "drawing";
        }
        if (mimeType != null && name.indexOf('.') < 0) {
            String lower = mimeType.toLowerCase(Locale.US);
            if (lower.contains("dxf")) {
                name = name + ".dxf";
            } else if (lower.contains("dwg") || lower.contains("acad") || lower.contains("autocad")) {
                name = name + ".dwg";
            }
        }
        return name;
    }

    /**
     * Return ".dwg", ".dxf", or ".dwt" if the file name or leading bytes look
     * like a drawing, or null otherwise (so non-drawings from ACTION_SEND
     * wildcard shares are rejected cleanly).
     */
    private static String detectDrawingExtension(File file) {
        String lowerName = file.getName().toLowerCase(Locale.US);
        if (lowerName.endsWith(".dwg")) {
            return ".dwg";
        }
        if (lowerName.endsWith(".dxf")) {
            return ".dxf";
        }
        if (lowerName.endsWith(".dwt")) {
            return ".dwt";
        }
        byte[] head = new byte[4096];
        int total = 0;
        try (InputStream in = new FileInputStream(file)) {
            while (total < head.length) {
                int read = in.read(head, total, head.length - total);
                if (read <= 0) {
                    break;
                }
                total += read;
            }
        } catch (Exception e) {
            return null;
        }
        if (total >= 4) {
            String magic4 = new String(head, 0, 4, StandardCharsets.US_ASCII);
            if ("AC10".equals(magic4) || "AC1.".equals(magic4)) {
                return ".dwg";
            }
        }
        if (total >= 18) {
            String magic18 = new String(head, 0, 18, StandardCharsets.US_ASCII);
            if ("AutoCAD Binary DXF".equals(magic18)) {
                return ".dxf";
            }
        }
        for (int i = 0; i < total; i++) {
            if (head[i] == 0) {
                return null;
            }
        }
        if (total == 0) {
            return null;
        }
        String text = new String(head, 0, total, StandardCharsets.ISO_8859_1);
        if (text.startsWith("\u00EF\u00BB\u00BF")) {
            text = text.substring(3);
        }
        String[] lines = text.split("\\r|\\n");
        String prev = "";
        for (String line : lines) {
            String trimmed = line.trim();
            if ("SECTION".equals(trimmed) && "0".equals(prev)) {
                return ".dxf";
            }
            if (!trimmed.isEmpty()) {
                prev = trimmed;
            }
        }
        return null;
    }

    /** Copy an externally opened or shared URI into its own cache folder so same-named files never collide. */
    private String copyExternal(Uri uri, String mimeType, boolean writable) {
        File root = new File(getCacheDir(), "opened");
        File dir = new File(root, "ext-" + externalSeq.incrementAndGet());
        dir.mkdirs();
        File out = new File(dir, displayName(uri, mimeType));
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream copy = new FileOutputStream(out)) {
            if (in == null) {
                Log.w("OCS", "could not open stream for " + uri);
                return "";
            }
            pipe(in, copy);
        } catch (Exception e) {
            Log.w("OCS", "could not copy " + uri + ": " + e);
            return "";
        }
        String detectedExt = detectDrawingExtension(out);
        if (detectedExt == null) {
            out.delete();
            dir.delete();
            showToast("Not a DWG/DXF drawing: " + out.getName());
            return "";
        }
        String lowerName = out.getName().toLowerCase(Locale.US);
        if (!lowerName.endsWith(".dwg") && !lowerName.endsWith(".dxf") && !lowerName.endsWith(".dwt")) {
            File renamed = new File(dir, out.getName() + detectedExt);
            if (out.renameTo(renamed)) {
                out = renamed;
            }
        }
        if (writable) {
            watch(out, uri);
        }
        return out.getPath();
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
