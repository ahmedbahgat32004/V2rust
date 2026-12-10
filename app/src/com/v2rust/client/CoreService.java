package com.v2rust.client;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import android.net.VpnService;
import android.os.Build;

import io.nekohasekai.libbox.CommandClient;
import io.nekohasekai.libbox.CommandClientHandler;
import io.nekohasekai.libbox.CommandClientOptions;
import io.nekohasekai.libbox.CommandServer;
import io.nekohasekai.libbox.CommandServerHandler;
import io.nekohasekai.libbox.ConnectionEvents;
import io.nekohasekai.libbox.Libbox;
import io.nekohasekai.libbox.LogIterator;
import io.nekohasekai.libbox.OutboundGroupItemIterator;
import io.nekohasekai.libbox.OutboundGroupIterator;
import io.nekohasekai.libbox.OverrideOptions;
import io.nekohasekai.libbox.StatusMessage;
import io.nekohasekai.libbox.StringIterator;
import io.nekohasekai.libbox.SystemProxyStatus;

/** Runs the core behind a VpnService. One connection at a time. */
public class CoreService extends VpnService implements CommandServerHandler {

    public static final String ACTION_START = "com.v2rust.client.START";
    public static final String ACTION_STOP = "com.v2rust.client.STOP";
    public static final String EXTRA_CONFIG = "config";
    public static final String EXTRA_NAME = "name";

    public static volatile String phase = "idle";
    public static volatile String reason = "";
    public static volatile long up = 0;
    public static volatile long down = 0;
    public static volatile boolean traffic = false;

    private static final int NOTIF = 1;
    private static final String CHANNEL = "v2rust";

    private CommandServer server;
    private CommandClient client;
    private Platform platform;

    public static String state() {
        if ("error".equals(phase)) return "error: " + reason;
        if ("connecting".equals(phase)) return "connecting";
        if ("connected".equals(phase)) return "connected";
        return "disconnected";
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? null : intent.getAction();
        if (ACTION_STOP.equals(action)) {
            shutdown();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (ACTION_START.equals(action)) {
            final String cfg = intent.getStringExtra(EXTRA_CONFIG);
            final String name = intent.getStringExtra(EXTRA_NAME);
            if (cfg == null) {
                phase = "error";
                reason = "no config";
                stopSelf();
                return START_NOT_STICKY;
            }
            notifyForeground(name);
            phase = "connecting";
            reason = "";
            new Thread(new Runnable() {
                @Override public void run() { start(cfg); }
            }).start();
        }
        return START_NOT_STICKY;
    }

    private void start(String cfg) {
        try {
            platform = new Platform(this, this);
            server = Libbox.newCommandServer(this, platform);
            server.start();
            server.startOrReloadService(cfg, new OverrideOptions());
            phase = "connected";
            startStatus();
        } catch (Throwable t) {
            phase = "error";
            reason = describe(t);
            shutdown();
            stopSelf();
        }
    }

    static String describe(Throwable t) {
        String m = t.getMessage();
        if (m == null || m.isEmpty()) m = t.getClass().getSimpleName();
        return m;
    }

    private void startStatus() {
        try {
            CommandClientOptions o = new CommandClientOptions();
            o.setStatusInterval(1000);
            o.addCommand(Libbox.CommandStatus);
            client = new CommandClient(new Handler(), o);
            client.connect();
        } catch (Throwable ignored) {
        }
    }

    private void shutdown() {
        try {
            if (client != null) {
                client.disconnect();
                client = null;
            }
        } catch (Throwable ignored) {
        }
        try {
            if (server != null) {
                server.closeService();
                server.close();
                server = null;
            }
        } catch (Throwable ignored) {
        }
        try {
            if (platform != null && platform.tun != null) {
                platform.tun.close();
                platform.tun = null;
            }
        } catch (Throwable ignored) {
        }
        platform = null;
        phase = "idle";
        up = 0;
        down = 0;
        traffic = false;
        try { stopForeground(true); } catch (Throwable ignored) { }
    }

    private void notifyForeground(String name) {
        try {
            NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
            if (Build.VERSION.SDK_INT >= 26 && nm != null) {
                NotificationChannel c = new NotificationChannel(CHANNEL, "v2rust", NotificationManager.IMPORTANCE_LOW);
                c.setShowBadge(false);
                nm.createNotificationChannel(c);
            }
            Intent open = new Intent(this, MainActivity.class);
            PendingIntent pi = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE);
            Notification.Builder b = Build.VERSION.SDK_INT >= 26
                    ? new Notification.Builder(this, CHANNEL)
                    : new Notification.Builder(this);
            b.setContentTitle("v2rust")
                    .setContentText(name == null || name.isEmpty() ? "connected" : name)
                    .setSmallIcon(android.R.drawable.ic_lock_lock)
                    .setOngoing(true)
                    .setContentIntent(pi);
            startForeground(NOTIF, b.build());
        } catch (Throwable ignored) {
        }
    }

    @Override public void onRevoke() {
        shutdown();
        stopSelf();
    }

    @Override public void onDestroy() {
        shutdown();
        super.onDestroy();
    }

    // CommandServerHandler

    @Override public int connectSSHAgent() { return -1; }

    @Override public SystemProxyStatus getSystemProxyStatus() { return new SystemProxyStatus(); }

    @Override public void serviceReload() { }

    @Override public void serviceStop() { }

    @Override public void setSystemProxyEnabled(boolean enabled) { }

    @Override public void triggerNativeCrash() { }

    @Override public void writeDebugMessage(String message) { }

    // status stream

    private static final class Handler implements CommandClientHandler {
        @Override public void clearLogs() { }
        @Override public void connected() { }
        @Override public void disconnected(String message) { }
        @Override public void initializeClashMode(StringIterator modeList, String current) { }
        @Override public void setDefaultLogLevel(int level) { }
        @Override public void updateClashMode(String mode) { }
        @Override public void writeConnectionEvents(ConnectionEvents events) { }
        @Override public void writeGroups(OutboundGroupIterator groups) { }
        @Override public void writeLogs(LogIterator logs) { }
        @Override public void writeOutbounds(OutboundGroupItemIterator outbounds) { }

        @Override public void writeStatus(StatusMessage status) {
            traffic = status.getTrafficAvailable();
            up = status.getUplink();
            down = status.getDownlink();
        }
    }
}
