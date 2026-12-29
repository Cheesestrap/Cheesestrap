package io.github.cheesestrap.app;

import android.app.PendingIntent;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.os.SystemClock;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.UnknownHostException;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** Downloads roblox, or a new version of ourselves, and puts it on the phone. */
class Installer {
    /**
     * The keys roblox signs its app with, sha256 of the certificates. They are
     * also in https://www.roblox.com/.well-known/assetlinks.json
     */
    private static final List<String> ROBLOX_KEYS = Arrays.asList(
            "2bebd189e8d3106401347056c93d045b61e20e22d0c3cbed85474aeb00a3d12a",
            "44932ea35a17a267372d71b54d1a0cb3da0dca5113e94406ae2fe18090ba1477");
    /** As they are written in the names of split files. */
    private static final List<String> ABIS =
            Arrays.asList("arm64_v8a", "armeabi_v7a", "armeabi", "x86_64", "x86");

    /** The one that hears from InstallResult. */
    static volatile Installer current;

    private final MainActivity activity;
    private final File dir;

    // what the window shows
    volatile String step;
    volatile int percent;
    private String installed;

    /** Grows with every start and every cancel, older work notices and stops. */
    private int run;
    private int session = -1;
    /** Android wants to ask something, but the window was not open. */
    private Intent ask;

    private static class Cancelled extends IOException {
    }

    /** Asking again would not help. */
    private static class Refused extends IOException {
        Refused(String why) {
            super(why);
        }
    }

    /** How often a download may break off without getting any further. */
    private static final int TRIES = 6;
    /** Which file the server is sending, to get the rest of the same one. */
    private String etag;

    Installer(MainActivity activity) {
        this.activity = activity;
        dir = new File(activity.getCacheDir(), "roblox");
        current = this;
    }

    synchronized String takeInstalled() {
        String how = installed;
        installed = null;
        return how;
    }

    /** The window is open again. */
    synchronized void resumed() {
        if (ask != null) activity.startActivity(ask);
        ask = null;
    }

    private void at(String next) {
        step = next;
        // a phone that falls asleep stops downloading
        activity.stayAwake(next != null);
    }

    synchronized void cancel() {
        run++;
        at(null);
        ask = null;
        if (session >= 0) {
            try {
                activity.getPackageManager().getPackageInstaller().abandonSession(session);
            } catch (RuntimeException e) {
                // it was already over
            }
            session = -1;
        }
    }

    /** `app` is roblox or our own name. */
    synchronized void start(String url, String app) {
        if (step != null) return;
        int mine = ++run;
        percent = 0;
        at("downloading");
        new Thread(() -> {
            try {
                clean();
                if (!dir.mkdirs()) throw new IOException("there is no room to work in");
                File file = new File(dir, "file");
                download(url, file, mine);
                go(mine, "checking");
                List<File> apks = unpack(file, mine);
                check(apks.get(0), app);
                go(mine, "installing");
                commit(apks, app, mine);
            } catch (Cancelled e) {
                // the user knows
            } catch (Exception e) {
                fail(mine, String.valueOf(e.getMessage()));
            } finally {
                synchronized (this) {
                    if (mine == run) clean();
                }
            }
        }).start();
    }

    private synchronized void go(int mine, String next) throws Cancelled {
        if (mine != run) throw new Cancelled();
        at(next);
    }

    private synchronized void fail(int mine, String why) {
        if (mine != run) return;
        at(null);
        installed = why;
    }

    private void clean() {
        File[] files = dir.listFiles();
        if (files != null) for (File file : files) file.delete();
        dir.delete();
    }

    /** Goes on where it broke off, phones lose their internet all the time. */
    private void download(String url, File to, int mine) throws IOException {
        etag = null;
        for (int left = TRIES; ; ) {
            long had = to.length();
            try {
                load(url, to, mine);
                return;
            } catch (Cancelled | Refused e) {
                throw e;
            } catch (IOException e) {
                // one that gets further each time may take as long as it likes
                if (to.length() > had) left = TRIES;
                if (--left == 0) {
                    if (e instanceof UnknownHostException) {
                        throw new IOException("there is no internet");
                    }
                    throw new IOException("the download broke off: " + e.getMessage());
                }
            }
            SystemClock.sleep(3000);
            go(mine, "downloading");
        }
    }

    private void load(String url, File to, int mine) throws IOException {
        HttpURLConnection web = (HttpURLConnection) new URL(url).openConnection();
        web.setConnectTimeout(20000);
        web.setReadTimeout(30000);
        web.setRequestProperty("Accept-Encoding", "identity");
        long have = to.length();
        if (have > 0 && etag != null) {
            web.setRequestProperty("Range", "bytes=" + have + "-");
            // the whole file when it is another one by now
            web.setRequestProperty("If-Range", etag);
        }
        try {
            int status = web.getResponseCode();
            if (status != 206) have = 0;
            if (status == 416) {
                to.delete();
                throw new IOException("the rest is not there");
            }
            if (status != 200 && status != 206) {
                throw new Refused("the server answered " + status);
            }
            etag = web.getHeaderField("ETag");
            // weak ones say nothing about the single bytes
            if (etag != null && etag.startsWith("W/")) etag = null;
            long size = web.getContentLengthLong();
            if (size > 0) size += have;
            try (InputStream in = web.getInputStream()) {
                long got = copy(in, to, have, size, mine);
                if (size > 0 && got != size) throw new IOException("a part is missing");
            }
        } finally {
            web.disconnect();
        }
    }

    private long copy(InputStream in, File to, long from, long size, int mine)
            throws IOException {
        long done = from;
        byte[] part = new byte[1 << 16];
        try (OutputStream out = new FileOutputStream(to, from > 0)) {
            for (int n; (n = in.read(part)) > 0; ) {
                out.write(part, 0, n);
                done += n;
                if (size > 0) percent = (int) (done * 100 / size);
                synchronized (this) {
                    if (mine != run) throw new Cancelled();
                }
            }
        }
        return done;
    }

    /**
     * The files to install, the main one first. A plain apk is already that,
     * apkm and xapk are zips with one apk for every part.
     */
    private List<File> unpack(File file, int mine) throws IOException {
        List<File> apks = new ArrayList<>();
        try (ZipFile zip = new ZipFile(file)) {
            if (zip.getEntry("AndroidManifest.xml") != null) {
                apks.add(file);
                return apks;
            }
            List<? extends ZipEntry> all = Collections.list(zip.entries());
            String abi = bestAbi(all);
            boolean fits = true;
            for (ZipEntry entry : all) {
                String name = entry.getName();
                if (!name.endsWith(".apk") || name.contains("/")) continue;
                String forAbi = abiOf(name);
                if (forAbi != null && abi == null) fits = false;
                if (forAbi != null && !forAbi.equals(abi)) continue;
                // never a name out of the zip
                File apk = new File(dir, apks.size() + ".apk");
                try (InputStream in = zip.getInputStream(entry)) {
                    copy(in, apk, 0, 0, mine);
                }
                boolean main = name.equals("base.apk") || name.equals(MainActivity.ROBLOX + ".apk");
                apks.add(main ? 0 : apks.size(), apk);
            }
            if (!fits) throw new IOException("it is made for another processor");
        } catch (java.util.zip.ZipException e) {
            throw new IOException("this is not an app");
        }
        if (apks.isEmpty()) throw new IOException("there is no app in this file");
        return apks;
    }

    private static String abiOf(String name) {
        for (String abi : ABIS) {
            if (name.contains(abi)) return abi;
        }
        return null;
    }

    private static String bestAbi(List<? extends ZipEntry> all) {
        for (String abi : Build.SUPPORTED_ABIS) {
            String wanted = abi.replace('-', '_');
            for (ZipEntry entry : all) {
                if (wanted.equals(abiOf(entry.getName()))) return wanted;
            }
        }
        return null;
    }

    /**
     * Android verifies the signature while it reads the file, we only have to
     * see whose it is. The other parts need the same one or android refuses.
     */
    @SuppressWarnings("deprecation")
    private void check(File apk, String app) throws Exception {
        int flags = PackageManager.GET_SIGNATURES;
        if (Build.VERSION.SDK_INT >= 28) flags |= PackageManager.GET_SIGNING_CERTIFICATES;
        PackageManager packages = activity.getPackageManager();
        PackageInfo info = packages.getPackageArchiveInfo(apk.getPath(), flags);
        if (info == null) throw new IOException("the file is broken or not an app");
        if (!app.equals(info.packageName)) throw new IOException("this is another app");
        String key = key(info);
        if (app.equals(MainActivity.ROBLOX)) {
            if (!ROBLOX_KEYS.contains(key)) {
                throw new IOException("it is a fake, roblox did not sign it");
            }
            return;
        }
        PackageInfo ours = packages.getPackageInfo(app, flags);
        if (key == null || !key.equals(key(ours))) {
            throw new IOException("it is signed with another key than this one. "
                    + "get it from cheesestrap.github.io");
        }
        if (info.versionCode <= ours.versionCode) {
            throw new IOException("the new one is not there yet, try again later");
        }
    }

    /** Who signed it, null when that is not exactly one. */
    @SuppressWarnings("deprecation")
    private static String key(PackageInfo info) throws Exception {
        Signature[] signers = info.signatures;
        if (Build.VERSION.SDK_INT >= 28 && info.signingInfo != null) {
            signers = info.signingInfo.getApkContentsSigners();
        }
        return signers == null || signers.length != 1 ? null : sha256(signers[0]);
    }

    private static String sha256(Signature signer) throws Exception {
        StringBuilder text = new StringBuilder();
        for (byte b : MessageDigest.getInstance("SHA-256").digest(signer.toByteArray())) {
            text.append(String.format("%02x", b));
        }
        return text.toString();
    }

    private void commit(List<File> apks, String app, int mine) throws IOException {
        PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(
                PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(app);
        if (Build.VERSION.SDK_INT >= 31) {
            // only counts for ourselves and for updates of what we installed
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = installer.createSession(params);
        synchronized (this) {
            if (mine != run) {
                installer.abandonSession(id);
                throw new Cancelled();
            }
            session = id;
        }
        try (PackageInstaller.Session it = installer.openSession(id)) {
            for (int i = 0; i < apks.size(); i++) {
                File apk = apks.get(i);
                try (InputStream in = new FileInputStream(apk);
                     OutputStream out = it.openWrite(i + ".apk", 0, apk.length())) {
                    byte[] part = new byte[1 << 16];
                    for (int n; (n = in.read(part)) > 0; ) out.write(part, 0, n);
                    it.fsync(out);
                }
            }
            Intent done = new Intent(activity, InstallResult.class);
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            // android fills in how it went
            if (Build.VERSION.SDK_INT >= 31) flags |= PendingIntent.FLAG_MUTABLE;
            it.commit(PendingIntent.getBroadcast(activity, id, done, flags).getIntentSender());
        } catch (SecurityException e) {
            // cancelled while it was being filled
            throw new Cancelled();
        }
    }

    @SuppressWarnings("deprecation")
    synchronized void result(Intent intent) {
        if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != session) return;
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS,
                PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            ask = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (activity.open) resumed();
            return;
        }
        session = -1;
        at(null);
        if (status == PackageInstaller.STATUS_SUCCESS) {
            installed = "ok";
        } else if (status != PackageInstaller.STATUS_FAILURE_ABORTED) {
            installed = String.valueOf(
                    intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        }
    }
}
