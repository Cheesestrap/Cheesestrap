package io.github.cheesestrap.app;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.IBinder;
import android.view.WindowInsets;
import android.view.WindowManager;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.UnknownHostException;

import rikka.shizuku.Shizuku;

/**
 * The window itself is drawn by the rust code. It calls the methods at the top,
 * from a thread of its own.
 */
public class MainActivity extends NativeActivity {
    static final String ROBLOX = "com.roblox.client";
    private static final String SHIZUKU = "moe.shizuku.privileged.api";
    /** Has to grow whenever FlagWriter changes. */
    private static final int WRITER_VERSION = 1;

    private volatile int barTop;
    private volatile int barBottom;
    private String written;
    volatile boolean open;
    private Installer installer;

    // called from rust

    /** Everything the window shows, see State in phone.rs. */
    public String state() throws JSONException {
        return new JSONObject()
                .putOpt("roblox", version(ROBLOX))
                .put("shizuku", shizuku())
                .put("abi", Build.SUPPORTED_ABIS[0])
                .put("top", barTop)
                .put("bottom", barBottom)
                .putOpt("written", takeWritten())
                .putOpt("step", installer.step)
                .put("percent", installer.percent)
                .putOpt("installed", installer.takeInstalled())
                .toString();
    }

    /**
     * Loads a page: the status and then every byte as one char, or an empty line
     * and the reason. The headers are one per line.
     */
    public String get(String url, String headers) {
        try {
            HttpURLConnection web = (HttpURLConnection) new URL(url).openConnection();
            web.setConnectTimeout(15000);
            web.setReadTimeout(15000);
            for (String header : headers.split("\n")) {
                String[] parts = header.split(": ", 2);
                if (parts.length == 2) web.setRequestProperty(parts[0], parts[1]);
            }
            try {
                int status = web.getResponseCode();
                if (status != 200) return status + "\n";
                ByteArrayOutputStream text = new ByteArrayOutputStream();
                byte[] part = new byte[1 << 14];
                try (InputStream in = web.getInputStream()) {
                    for (int n; (n = in.read(part)) > 0; ) text.write(part, 0, n);
                }
                return status + "\n" + text.toString("ISO-8859-1");
            } finally {
                web.disconnect();
            }
        } catch (UnknownHostException e) {
            return "\nthere is no internet";
        } catch (IOException e) {
            return "\n" + e.getMessage();
        }
    }

    public void install(String url) {
        installer.start(url, ROBLOX);
    }

    /** Android closes us at the end of it. */
    public void installSelf(String url) {
        installer.start(url, getPackageName());
    }

    public void cancelInstall() {
        installer.cancel();
    }

    public void writeFlags(String flags) {
        takeWritten();
        runOnUiThread(() -> {
            try {
                Shizuku.bindUserService(writer(), new Connection(flags));
            } catch (Throwable e) {
                setWritten(String.valueOf(e.getMessage()));
            }
        });
    }

    public void play() {
        Intent start = getPackageManager().getLaunchIntentForPackage(ROBLOX);
        if (start == null) throw new IllegalStateException("roblox is not installed");
        startActivity(start);
    }

    public void leave() {
        moveTaskToBack(true);
    }

    /** Does whatever comes next on the way to a working shizuku. */
    public void fixShizuku() {
        switch (shizuku()) {
            case "ready":
                return;
            case "ask":
                Shizuku.requestPermission(0);
                return;
            case "missing":
                try {
                    open("market://details?id=" + SHIZUKU);
                } catch (ActivityNotFoundException e) {
                    open("https://shizuku.rikka.app/download/");
                }
                return;
            default:
                Intent it = getPackageManager().getLaunchIntentForPackage(SHIZUKU);
                if (it != null) startActivity(it);
        }
    }

    // the rest is ours

    private void open(String address) {
        startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(address)));
    }

    void stayAwake(boolean on) {
        int flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
        runOnUiThread(() -> getWindow().setFlags(on ? flag : 0, flag));
    }

    private String shizuku() {
        try {
            if (!Shizuku.pingBinder()) {
                return version(SHIZUKU) == null ? "missing" : "stopped";
            }
            if (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) {
                return "ready";
            }
            return Shizuku.shouldShowRequestPermissionRationale() ? "denied" : "ask";
        } catch (RuntimeException e) {
            // it can go away between two of these questions
            return "stopped";
        }
    }

    private String version(String app) {
        try {
            return getPackageManager().getPackageInfo(app, 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
    }

    private synchronized void setWritten(String result) {
        written = result;
    }

    private synchronized String takeWritten() {
        String result = written;
        written = null;
        return result;
    }

    private Shizuku.UserServiceArgs writer() {
        return new Shizuku.UserServiceArgs(new ComponentName(this, FlagWriter.class))
                .daemon(false)
                .processNameSuffix("writer")
                .tag("writer")
                .version(WRITER_VERSION);
    }

    private final class Connection implements ServiceConnection {
        private final String flags;

        Connection(String flags) {
            this.flags = flags;
        }

        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            // closing roblox takes a moment, the window should not wait for it
            new Thread(() -> {
                String result;
                try {
                    result = IFlagWriter.Stub.asInterface(binder).write(flags);
                } catch (Exception e) {
                    result = String.valueOf(e.getMessage());
                }
                setWritten(result == null ? "ok" : result);
                try {
                    Shizuku.unbindUserService(writer(), this, true);
                } catch (Exception e) {
                    // shizuku is gone, and the writer with it
                }
            }).start();
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
        }
    }

    @Override
    protected void onCreate(Bundle saved) {
        getWindow().getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            readBars(insets);
            return view.onApplyWindowInsets(insets);
        });
        // the rust side starts asking right after this
        installer = new Installer(this);
        super.onCreate(saved);
    }

    @Override
    protected void onResume() {
        super.onResume();
        open = true;
        installer.resumed();
    }

    @Override
    protected void onPause() {
        open = false;
        super.onPause();
    }

    @SuppressWarnings("deprecation")
    private void readBars(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            barTop = bars.top;
            barBottom = bars.bottom;
        } else {
            barTop = insets.getSystemWindowInsetTop();
            barBottom = insets.getSystemWindowInsetBottom();
        }
    }
}
