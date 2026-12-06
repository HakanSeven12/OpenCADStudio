package org.opencadstudio.app;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * NativeActivity plus what native code cannot do alone: the result of the
 * system file picker comes back to an activity, and links open through an
 * intent. Native code calls these over JNI.
 */
public class OcsActivity extends NativeActivity {
    private static final int PICK = 1;

    /** The picked file's copy, "" when cancelled, null while undecided. */
    private static volatile String picked;

    /** Show the system picker; the answer comes from takePicked(). */
    public void pickFile() {
        picked = null;
        final Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        runOnUiThread(new Runnable() {
            public void run() {
                try {
                    startActivityForResult(intent, PICK);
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
        if (request != PICK) {
            super.onActivityResult(request, result, data);
            return;
        }
        final Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            picked = "";
            return;
        }
        new Thread(new Runnable() {
            public void run() {
                picked = copy(uri);
            }
        }).start();
    }

    /** Copy the document into the cache under its own name: the app opens files by path. */
    private String copy(Uri uri) {
        String name = "drawing";
        try (Cursor cursor = getContentResolver()
                .query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                name = new File(cursor.getString(0)).getName();
            }
        } catch (Exception e) {
            // Keep the fallback name.
        }
        File dir = new File(getCacheDir(), "opened");
        dir.mkdirs();
        File out = new File(dir, name);
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream copy = new FileOutputStream(out)) {
            byte[] buffer = new byte[1 << 16];
            int read;
            while ((read = in.read(buffer)) > 0) {
                copy.write(buffer, 0, read);
            }
            return out.getPath();
        } catch (Exception e) {
            return "";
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
