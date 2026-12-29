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
import android.telephony.TelephonyManager;
import android.view.WindowInsets;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.UnknownHostException;
import java.util.Locale;

import javax.net.ssl.HttpsURLConnection;

import rikka.shizuku.Shizuku;

/**
 * The window itself is drawn by the rust code. It calls the methods at the top,
 * from a thread of its own.
 */
public class MainActivity extends NativeActivity {
    static final String ROBLOX = "com.roblox.client";
    private static final String SHIZUKU = "moe.shizuku.privileged.api";
    private static final String MARKET = "com.android.vending";
    /** Has to grow whenever FlagWriter changes. */
    private static final int WRITER_VERSION = 1;
    private static final int PICK_FILE = 1;

    private volatile int barTop;
    private volatile int barBottom;
    private String written;
    private Installer installer;

    // called from rust

    /** Everything the window shows, see State in phone.rs. */
    public String state() throws JSONException {
        return new JSONObject()
                .putOpt("roblox", version(ROBLOX))
                .put("shizuku", shizuku())
                .put("market", getPackageManager().getLaunchIntentForPackage(MARKET) != null)
                .put("country", country())
                .put("top", barTop)
                .put("bottom", barBottom)
                .putOpt("written", takeWritten())
                .putOpt("step", installer.step)
                .put("percent", installer.percent)
                .putOpt("failed", installer.takeFailed())
                .toString();
    }

    /** Loads a page: the status and the text, or an empty line and the reason. */
    public String get(String url) {
        try {
            HttpsURLConnection web = (HttpsURLConnection) new URL(url).openConnection();
            web.setConnectTimeout(15000);
            web.setReadTimeout(15000);
            try {
                int status = web.getResponseCode();
                if (status != 200) return status + "\n";
                ByteArrayOutputStream text = new ByteArrayOutputStream();
                byte[] part = new byte[1 << 14];
                try (InputStream in = web.getInputStream()) {
                    for (int n; (n = in.read(part)) > 0; ) text.write(part, 0, n);
                }
                return status + "\n" + text.toString("UTF-8");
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
        installer.fromStore(url);
    }

    public void cancelInstall() {
        installer.cancel();
    }

    public void pickFile() {
        // the type of an apkm is anybody's guess
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*");
        startActivityForResult(pick, PICK_FILE);
    }

    public void open(String address) {
        startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(address)));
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

    /** The sim knows best, the store goes by it too. */
    private String country() {
        String sim = getSystemService(TelephonyManager.class).getSimCountryIso();
        return sim == null || sim.isEmpty() ? Locale.getDefault().getCountry() : sim;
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
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == PICK_FILE && result == RESULT_OK && data != null && data.getData() != null) {
            installer.fromFile(data.getData());
        }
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
