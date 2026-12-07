package io.github.openoffice;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;

/**
 * Thin NativeActivity subclass that bridges Android's Storage Access Framework
 * (ACTION_OPEN_DOCUMENT) and incoming VIEW/SEND intents into the Rust engine.
 */
public class MainActivity extends NativeActivity {
    private static final int REQ_OPEN_DOCUMENT = 4001;
    private static final int MAX_BYTES = 128 * 1024 * 1024;

    public volatile boolean hasPendingFile = false;
    private volatile String pendingName = null;
    private volatile byte[] pendingBytes = null;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        handleIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIntent(intent);
    }

    /** Called from Rust via JNI when the user taps "Open file". */
    public void openFilePicker() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                try {
                    startActivityForResult(intent, REQ_OPEN_DOCUMENT);
                } catch (Exception ignored) {
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_OPEN_DOCUMENT && resultCode == RESULT_OK && data != null) {
            Uri uri = data.getData();
            if (uri != null) {
                loadUriAsync(uri);
            }
        }
    }

    /** Called from Rust via JNI once `hasPendingFile` is true. */
    public synchronized String takePendingName() {
        String n = pendingName;
        pendingName = null;
        return n != null ? n : "Document";
    }

    /** Called from Rust via JNI right after `takePendingName`. */
    public synchronized byte[] takePendingBytes() {
        byte[] b = pendingBytes;
        pendingBytes = null;
        hasPendingFile = false;
        return b;
    }

    private void handleIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        String action = intent.getAction();
        Uri uri = null;

        if (Intent.ACTION_VIEW.equals(action)) {
            uri = intent.getData();
        } else if (Intent.ACTION_SEND.equals(action)) {
            uri = intent.getParcelableExtra(Intent.EXTRA_STREAM);
        }

        if (uri == null) {
            ClipData clip = intent.getClipData();
            if (clip != null && clip.getItemCount() > 0) {
                uri = clip.getItemAt(0).getUri();
            }
        }

        if (uri != null) {
            loadUriAsync(uri);
        }
    }

    private void loadUriAsync(final Uri uri) {
        new Thread(new Runnable() {
            @Override
            public void run() {
                String name = queryDisplayName(uri);
                byte[] bytes = readAllBytes(uri);
                if (bytes != null) {
                    synchronized (MainActivity.this) {
                        pendingName = name;
                        pendingBytes = bytes;
                        hasPendingFile = true;
                    }
                }
            }
        }, "openoffice-io").start();
    }

    private String queryDisplayName(Uri uri) {
        Cursor cursor = null;
        try {
            cursor = getContentResolver().query(
                    uri,
                    new String[]{OpenableColumns.DISPLAY_NAME},
                    null,
                    null,
                    null
            );
            if (cursor != null && cursor.moveToFirst()) {
                int idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) {
                    String name = cursor.getString(idx);
                    if (name != null && !name.trim().isEmpty()) {
                        return name.trim();
                    }
                }
            }
        } catch (Exception ignored) {
        } finally {
            if (cursor != null) {
                try {
                    cursor.close();
                } catch (Exception ignored) {
                }
            }
        }
        String seg = uri.getLastPathSegment();
        if (seg != null) {
            int slash = seg.lastIndexOf('/');
            String leaf = slash >= 0 ? seg.substring(slash + 1) : seg;
            if (!leaf.trim().isEmpty()) {
                return leaf.trim();
            }
        }
        return "Document";
    }

    private byte[] readAllBytes(Uri uri) {
        InputStream in = null;
        try {
            in = getContentResolver().openInputStream(uri);
            if (in == null) {
                return null;
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[65536];
            int total = 0;
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
                total += n;
                if (total > MAX_BYTES) {
                    break;
                }
            }
            return out.toByteArray();
        } catch (Exception ignored) {
            return null;
        } finally {
            if (in != null) {
                try {
                    in.close();
                } catch (Exception ignored) {
                }
            }
        }
    }
}
