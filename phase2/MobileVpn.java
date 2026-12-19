package com.v2rust.client;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.VpnService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import java.io.File;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import io.nekohasekai.libbox.*;
import org.json.JSONObject;

/** The service owns the tunnel, libbox, and the connected-session notification. */
public final class MobileVpn extends VpnService implements CommandServerHandler {
    public static final String START = "v2rust.mobile.START";
    public static final String STOP = "v2rust.mobile.STOP";
    public static volatile int state = 0; // 0 idle, 1 connecting, 2 connected, 3 error, 4 stopping
    public static volatile long bytes = -1;
    /** Session counters exactly as the core reports them; -1 before the first status. */
    public static volatile long down = -1;
    public static volatile long up = -1;
    public static volatile String error = "";
    /**
     * Always-on VPN and Block connections without VPN are settings only the phone's owner
     * can change, in Android's own VPN screen; no app can set them. Only a running
     * VpnService can read them back, so the last values read live here: -1 means nothing
     * has read them yet in this process, which is the honest answer when the service has
     * never run.
     */
    public static volatile int alwaysOn = -1;
    public static volatile int lockdown = -1;
    private static volatile MobileVpn instance;
    private static volatile long guardReadAt;
    private static final String CHANNEL = "v2rust-vpn";
    private static final int NOTIFICATION = 41;
    private static boolean initialized;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile int generation;
    private volatile boolean allowIpv6;
    private CommandServer server;
    private CommandClient client;
    private Platform platform;
    private long lastShown = -1;
    private boolean totalShown;
    /** How far the last start got, so a start that hangs says where. */
    private volatile String stage = "idle";

    @Override public void onCreate() {
        super.onCreate();
        instance = this;
        refreshGuard(true);
    }

    /**
     * Re-read the two system switches. The owner changes them in Android's settings and
     * nothing tells the app when they do, so it reads them again on every start and when
     * the screen comes back; the two-second gate keeps that off the frame path.
     */
    public static void refreshGuard(boolean force) {
        MobileVpn service = instance;
        if (service == null) return;
        long now = System.currentTimeMillis();
        if (!force && now - guardReadAt < 2000) return;
        guardReadAt = now;
        try {
            alwaysOn = service.isAlwaysOn() ? 1 : 0;
            lockdown = service.isLockdownEnabled() ? 1 : 0;
        } catch (RuntimeException ex) {
            alwaysOn = -1;
            lockdown = -1;
        }
    }

    /**
     * 0 when nothing can be read, otherwise bit 1 for always-on, bit 2 for lockdown and
     * bit 4 to say a running service answered.
     */
    public static int guardState() {
        MobileVpn service = instance;
        if (service == null) return 0;
        refreshGuard(false);
        int bits = 4;
        if (alwaysOn == 1) bits |= 1;
        if (lockdown == 1) bits |= 2;
        return bits;
    }

    /** The tile follows the app: every state the service publishes is announced to it. */
    private static void announce() {
        if (instance == null) return;
        try {
            V2rustTile.push(instance);
        } catch (Throwable ignored) {
            // No tile, no listener: announcing is best effort and never a reason to fail.
        }
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        if (intent == null || STOP.equals(intent.getAction())) {
            end(id);
            return START_NOT_STICKY;
        }
        if (!START.equals(intent.getAction()) || state == 1 || state == 2 || state == 4) return START_NOT_STICKY;
        final String link = intent.getStringExtra("link");
        allowIpv6 = intent.getBooleanExtra("ipv6", false);
        final int mode = intent.getIntExtra("mode", 0);
        final String packages = intent.getStringExtra("packages");
        error = "";
        bytes = -1;
        down = -1;
        up = -1;
        lastShown = -1;
        totalShown = false;
        state = 1;
        announce();
        final int next = ++generation;
        try {
            NotificationManager nm = getSystemService(NotificationManager.class);
            if (Build.VERSION.SDK_INT >= 26) nm.createNotificationChannel(new NotificationChannel(CHANNEL,"v2rust VPN",NotificationManager.IMPORTANCE_LOW));
            // From API 34 a foreground start that names no type is refused outright, and the
            // refusal arrives as an exception rather than a flag: the tunnel would never come
            // up while the screen kept its last state. The manifest declares specialUse, so
            // the start names the same type, and a refusal is turned into a failed state the
            // UI reads instead of a service that quietly is not there.
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(NOTIFICATION, notification("Starting VPN"),
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
            } else {
                startForeground(NOTIFICATION, notification("Starting VPN"));
            }
        } catch (RuntimeException ex) {
            state = 3;
            announce();
            error = "foreground refused: " + ex.getClass().getSimpleName();
            Log.e("v2rust-phase4", "v2rust foreground refused type=specialUse sdk="
                + Build.VERSION.SDK_INT + " " + ex.getClass().getSimpleName());
            stopSelf(id);
            return START_NOT_STICKY;
        }
        worker.execute(() -> startSession(link, next, id, mode, packages));
        return START_NOT_STICKY;
    }

    /**
     * One TCP connect to the server's own endpoint, five seconds. It proves the server is
     * there and answers on that port; it does not prove the account is valid, which only a
     * real request through the outbound can.
     */
    private static void reachable(String host, int port) {
        if (host == null || host.isEmpty() || port <= 0 || port > 65535) {
            throw new IllegalStateException("bad endpoint");
        }
        java.net.Socket socket = new java.net.Socket();
        try {
            socket.connect(new java.net.InetSocketAddress(host, port), 5000);
        } catch (java.io.IOException e) {
            throw new IllegalStateException("server unreachable: " + e.getClass().getSimpleName(), e);
        } finally {
            try { socket.close(); } catch (java.io.IOException ignored) { }
        }
    }

    /** libbox setup is global, so the activity and the service share it. */
    static synchronized void ensureSetup(android.content.Context ctx) throws Exception {
        if (initialized) return;
        File work = new File(ctx.getFilesDir(), "vpn");
        if (!work.isDirectory() && !work.mkdirs()) throw new IllegalStateException("Missing storage");
        SetupOptions o = new SetupOptions();
        o.setBasePath(work.getAbsolutePath());
        o.setWorkingPath(work.getAbsolutePath());
        o.setTempPath(ctx.getCacheDir().getAbsolutePath());
        o.setCrashReportSource("v2rust");
        o.setLogMaxLines(128);
        Libbox.setup(o);
        initialized = true;
    }

    private void startSession(String link, int token, int id, int mode, String packages) {
        if (token != generation) return;
        watch(token);
        try {
            stage = "setup";
            Log.i("v2rust-phase4", "vpn stage setup");
            ensureSetup(this);
            stage = "config";
            Log.i("v2rust-phase4", "vpn stage config");
            Config.Server parsed = Config.parse(link);
            // The core starts the tunnel without dialling the server, so a server that is
            // down, moved or firewalled would still read as connected. Ask the endpoint
            // first: this is the same socket the core will open, and nothing is sent.
            stage = "reachability";
            Log.i("v2rust-phase4", "vpn stage reachability");
            reachable(parsed.host, parsed.port);
            String config = com.v2rust.client.Builder.build(parsed, allowIpv6);
            // The gate has to tell "the switch never reached the service" apart from "the
            // core dropped the request", and the config is the only place that shows it.
            android.util.Log.i("v2rust-phase4", "mobile UI config ipv6=" + allowIpv6
                + " reject_v6=" + config.contains("\"ip_version\": 6"));
            config = withCoreLog(config);
            Libbox.checkConfig(config);
            stage = "command server";
            Log.i("v2rust-phase4", "vpn stage command server");
            platform = new Platform(this, this, mode, packages);
            server = Libbox.newCommandServer(this, platform);
            server.start();
            stage = "vpn service";
            Log.i("v2rust-phase4", "vpn stage vpn service");
            server.startOrReloadService(config, new OverrideOptions());
            if (platform.tun == null || !platform.tun.getFileDescriptor().valid()) throw new IllegalStateException("Missing tun");
            stage = "usage baseline";
            Log.i("v2rust-phase4", "vpn stage usage baseline");
            AppUsage.reset(this);
            stage = "traffic status";
            Log.i("v2rust-phase4", "vpn stage traffic status");
            CommandClientOptions options = new CommandClientOptions();
            options.setStatusInterval(5_000_000_000L); // libbox expects Go duration nanoseconds
            options.addCommand(Libbox.CommandStatus);
            client = new CommandClient(new StatusHandler(token), options);
            client.connect();
            main.post(() -> {
                if (token != generation) return;
                state = 2;
            announce();
                stage = "connected";
                if (!publishUsage(token)) getSystemService(NotificationManager.class).notify(NOTIFICATION, notification("Waiting for usage"));
                Log.i("v2rust-phase4", "tun and core connected");
            });
        } catch (Throwable ex) {
            // The screen gets a sentence, the log gets the stage: a failure the user can
            // act on, and the one line that says where it happened.
            if ("reachability".equals(stage)) {
                // The sentence is Arabic written as escapes: javac reads these sources as
                // US-ASCII.
                error = "\u0627\u0644\u062e\u0627\u062f\u0645\u0020\u0644\u0627\u0020\u064a\u0633\u062a\u062c\u064a\u0628\u0020\u0639\u0644\u0649\u0020\u0647\u0630\u0627\u0020\u0627\u0644\u0639\u0646\u0648\u0627\u0646\u002e";
                Log.e("v2rust-phase4", "VPN unreachable: " + ex.getClass().getSimpleName());
            } else {
                error = "start failed at " + stage + ": " + ex.getClass().getSimpleName();
                Log.e("v2rust-phase4", "VPN " + error);
            }
            dumpCoreLog("the start failed");
            closeSession();
            main.post(() -> {
                if (token != generation) return;
                state = 3;
            announce();
                bytes = -1;
                down = -1;
                up = -1;
                stopForeground(true);
                stopSelf(id);
            });
        }
    }

    /**
     * The core's own log. It records where traffic went, so it says only what went
     * wrong, it is capped, and it never leaves private storage: not to a backup, and
     * not to logcat. The rest of the config is the Windows client's.
     */
    private String withCoreLog(String config) throws Exception {
        JSONObject root = new JSONObject(config);
        JSONObject log = new JSONObject()
                .put("level", "warn")
                .put("timestamp", true)
                .put("output", rotateCoreLog().getAbsolutePath());
        root.put("log", log);
        return root.toString(2);
    }

    /** One file of at most 64 KB and the one before it: nothing grows without a cap. */
    private File rotateCoreLog() {
        File current = new File(getFilesDir(), "core.log");
        File previous = new File(getFilesDir(), "core.log.1");
        if (current.isFile() && current.length() > 64 * 1024) {
            if (previous.isFile()) previous.delete();
            if (!current.renameTo(previous)) current.delete();
        }
        return current;
    }

    /** If the start has not landed in twenty seconds, log where it is stuck. */
    private void watch(int token) {
        Thread watcher = new Thread(() -> {
            try { Thread.sleep(20_000); } catch (InterruptedException ignored) { return; }
            if (token != generation || state == 2) return;
            Log.e("v2rust-phase4", "vpn stuck at stage " + stage + " after 20 s");
            dumpCoreLog("the start hung at " + stage);
        }, "v2rust-watch");
        watcher.setDaemon(true);
        watcher.start();
    }

    /**
     * Says where the core's log is and how big it is, and nothing about its contents:
     * the log records where traffic went, and logcat is readable by every tool on the
     * device.
     */
    private void dumpCoreLog(String why) {
        File file = new File(getFilesDir(), "core.log");
        if (!file.isFile()) {
            Log.w("v2rust-phase4", "no core log after " + why);
            return;
        }
        Log.w("v2rust-phase4", "core log after " + why + ": " + file.length() + " bytes, kept on the device");
    }

    private Notification notification(String text) {
        Intent launch = getPackageManager().getLaunchIntentForPackage(getPackageName());
        PendingIntent open = launch == null ? null : PendingIntent.getActivity(this, 0, launch, PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b = Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, CHANNEL) : new Notification.Builder(this);
        Notification.Builder built = b.setContentTitle("v2rust VPN").setContentText(text)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setOngoing(true).setOnlyAlertOnce(true).setContentIntent(open);
        // The notification is the one place the tunnel can be stopped from outside the app,
        // so it carries the stop control itself. The label is Arabic written as escapes,
        // because javac reads these sources as US-ASCII.
        Intent stop = new Intent(this, MobileVpn.class).setAction(STOP);
        PendingIntent stopIntent = PendingIntent.getService(this, 1, stop, PendingIntent.FLAG_IMMUTABLE);
        built.addAction(new Notification.Action.Builder(
            android.R.drawable.ic_menu_close_clear_cancel, "\u0625\u064a\u0642\u0627\u0641", stopIntent).build());
        // \u0641\u062a\u062d: open the app. An action rather than only the content tap, because the
        // content intent is what a tap anywhere on the notification does and the brief asks for
        // the two controls to be named. Neither action starts ConnectedActivity: this one goes
        // to the launcher, and the stop above goes straight to the service.
        if (open != null) {
            built.addAction(new Notification.Action.Builder(
                android.R.drawable.ic_menu_view, "\u0641\u062a\u062d", open).build());
        }
        return built.build();
    }

    private boolean publishUsage(int token) {
        long total = bytes;
        if (token != generation || state != 2 || total < 0) return false;
        if (total != lastShown) {
            lastShown = total;
            String usage = "Session data: " + android.text.format.Formatter.formatShortFileSize(this, total);
            getSystemService(NotificationManager.class).notify(NOTIFICATION, notification(usage));
            if (!totalShown) {
                totalShown = true;
                Log.i("v2rust-phase4", "session notification fed by core totals");
            }
        }
        return true;
    }

    private void end(int id) {
        final int token = ++generation;
        state = 4;
        announce();
        try { worker.execute(() -> {
            closeSession();
            main.post(() -> {
                if (token != generation) return;
                bytes = -1;
                down = -1;
                up = -1;
                state = 0;
                // The tile follows every state the service publishes, and off is one of them:
                // without this the tile sat on the stopping label until the shade was next
                // opened, which is the one state a person would notice being wrong.
                announce();
                stopForeground(true);
                if (id == 0) stopSelf(); else stopSelf(id);
                Log.i("v2rust-phase4", "VPN disconnected");
            });
        }); } catch (RuntimeException ex) {
            // The executor is gone, because the service was destroyed under us. Say so
            // instead of leaving the state looking like a clean stop.
            state = 0;
            Log.w("v2rust-phase4", "disconnect could not be scheduled: " + ex.getClass().getSimpleName());
        }
    }

    private void closeSession() {
        try { if (client != null) client.disconnect(); } catch (Throwable ignored) { }
        client = null;
        if (server != null) {
            try { server.closeService(); } catch (Throwable ignored) { }
            try { server.close(); } catch (Throwable ignored) { }
            server = null;
        }
        try { if (platform != null && platform.tun != null) platform.tun.close(); } catch (Throwable ignored) { }
        platform = null;
    }

    @Override public void onRevoke() { end(0); }
    @Override public void onDestroy() {
        if (instance == this) instance = null;
        ++generation;
        state = 0;
        bytes = -1;
        down = -1;
        up = -1;
        try { worker.execute(this::closeSession); } catch (RuntimeException ex) {
            Log.w("v2rust-phase4", "close could not be scheduled: " + ex.getClass().getSimpleName());
        }
        worker.shutdown();
        super.onDestroy();
    }
    @Override public int connectSSHAgent() { return -1; }
    @Override public SystemProxyStatus getSystemProxyStatus() { return new SystemProxyStatus(); }
    @Override public void serviceReload() { }
    @Override public void serviceStop() { main.post(() -> end(0)); }
    @Override public void setSystemProxyEnabled(boolean enabled) { }
    @Override public void triggerNativeCrash() { }
    @Override public void writeDebugMessage(String message) { }

    private final class StatusHandler implements CommandClientHandler {
        private final int token;
        StatusHandler(int token) { this.token = token; }
        @Override public void writeStatus(StatusMessage values) {
            if (!values.getTrafficAvailable() || token != generation) return;
            final long sent = Math.max(0, values.getUplinkTotal());
            final long received = Math.max(0, values.getDownlinkTotal());
            final long total = Long.MAX_VALUE - sent < received ? Long.MAX_VALUE : sent + received;
            main.post(() -> {
                if (token != generation) return;
                bytes = Math.max(bytes, total);
                down = Math.max(down, received);
                up = Math.max(up, sent);
                publishUsage(token);
            });
        }
        @Override public void clearLogs() { }
        @Override public void connected() { }
        @Override public void disconnected(String message) { }
        @Override public void initializeClashMode(StringIterator modes, String mode) { }
        @Override public void setDefaultLogLevel(int level) { }
        @Override public void updateClashMode(String mode) { }
        @Override public void writeConnectionEvents(ConnectionEvents events) { }
        @Override public void writeGroups(OutboundGroupIterator groups) { }
        @Override public void writeLogs(LogIterator logs) { }
        @Override public void writeOutbounds(OutboundGroupItemIterator outbounds) { }
    }
}
