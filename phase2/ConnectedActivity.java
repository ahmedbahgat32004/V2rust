package com.v2rust.client;

import android.Manifest;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.VpnService;
import android.os.Build;
import android.util.Log;
import com.v2rust.client.phase3.MobileActivity;

/** UI-side platform calls only. The service remains active when this activity closes. */
public class ConnectedActivity extends MobileActivity {
    private static final int VPN_CONSENT = 401;
    private static final int NOTIFICATION_CONSENT = 402;
    private volatile int requestState;
    private volatile int latency = 0;
    private String pendingLink;
    /** The per-app routing the UI asked for, carried to the service with the start. */
    private int pendingMode;
    private String pendingPackages = "";
    private boolean pendingIpv6;

    /** What the running service last read of the two system switches; 0 when nothing did. */
    public int guardState() { return MobileVpn.guardState(); }

    /** The two switches live in Android's VPN screen, and this is the only way in. */
    public void openVpnSettings() {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(android.provider.Settings.ACTION_VPN_SETTINGS));
            } catch (RuntimeException ex) {
                Log.w("v2rust-phase4", "vpn settings did not open: " + ex.getClass().getSimpleName());
            }
        });
    }

    public void requestVpn(String link, boolean allowIpv6, int perAppMode, String packages) {
        runOnUiThread(() -> {
            if (pendingLink != null || MobileVpn.state == 1 || MobileVpn.state == 2 || MobileVpn.state == 4) return;
            pendingLink = link;
            pendingIpv6 = allowIpv6;
            pendingMode = perAppMode;
            pendingPackages = packages == null ? "" : packages;
            requestState = 1;
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                // Asked once, and a denial is respected: connecting goes ahead, and the
                // screen says the tunnel is running without a notification rather than
                // asking again on every attempt.
                if (!notificationAsked()) {
                    markNotificationAsked();
                    requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, NOTIFICATION_CONSENT);
                    return;
                }
            }
            requestVpnPermission();
        });
    }

    private void requestVpnPermission() {
        try {
            Intent prompt = VpnService.prepare(this);
            if (prompt != null) startActivityForResult(prompt, VPN_CONSENT);
            else startVpnService();
        } catch (RuntimeException e) {
            pendingLink = null;
            requestState = 3;
        }
    }

    private void startVpnService() {
        if (pendingLink == null) return;
        String link = pendingLink;
        boolean ipv6 = pendingIpv6;
        pendingLink = null;
        try {
            // The same entry point the Quick Settings tile uses, so the consent check and the
            // start itself live in one place and cannot drift apart.
            if (Tunnel.startWith(this, link, ipv6, pendingMode, pendingPackages) == Tunnel.NEEDS_APP) {
                requestState = 3;
                Log.w("v2rust-phase4", "vpn start needs the app: " + Tunnel.reason);
                return;
            }
            // A service that never answers is a failure, not a stop: showing "stopped"
            // and then flipping back to "connecting" when it finally wakes up is worse
            // than saying plainly that the start did not land.
            getWindow().getDecorView().postDelayed(() -> {
                if (requestState == 1 && MobileVpn.state == 0) {
                    requestState = 3;
                    Log.e("v2rust-phase4", "no answer from the VPN service in 8 s");
                }
            }, 8000);
        } catch (RuntimeException e) {
            requestState = 3;
            Log.e("v2rust-phase4","service request failed: " + e.getClass().getSimpleName());
        }
    }

    // <test-hook>
    @Override protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        readTestAction(getIntent());
    }
    // </test-hook>

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(code, permissions, grants);
        if (code == NOTIFICATION_CONSENT && pendingLink != null) requestVpnPermission();
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code,result,data);
        if (code == VPN_CONSENT) {
            if (result == RESULT_OK) startVpnService();
            else { pendingLink = null; requestState = 0; }
        }
    }

    // <test-hook>
    /**
     * A test hook for the CI gates only: the intent that starts the activity may name a
     * screen to open or a probe to run, so a gate drives the app's own code paths instead
     * of guessing where a widget sits on the canvas. build.sh removes everything between
     * these markers from a release build, and ci/verify-apk.py fails the release if any of
     * it survives into the shipped APK.
     */
    private String testAction;

    public String takeTestAction() {
        String action = testAction;
        testAction = null;
        return action == null ? "" : action;
    }

    // <test-hook>
    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        readTestAction(intent);
    }

    private void readTestAction(Intent intent) {
        if (intent == null) return;
        String screen = intent.getStringExtra("v2rust.screen");
        if (screen != null && !screen.isEmpty()) testAction = "screen:" + screen;
        if (intent.getBooleanExtra("v2rust.probe", false)) testAction = "probe";
        String tunnel = intent.getStringExtra("v2rust.tunnel");
        if (tunnel != null && !tunnel.isEmpty()) testAction = "tunnel:" + tunnel;
    }
    // </test-hook>

    // </test-hook>

    /** Set when the activity comes back to the front, read once by the app. */
    private static volatile boolean resumed;

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        // The two VPN switches are changed in another app, so the app cannot be told when
        // they move. Coming back to this screen is the moment it can look again.
        MobileVpn.refreshGuard(true);
        Log.i("v2rust-phase4", "guard re-read on resume");
    }

    public boolean takeResume() {
        if (!resumed) return false;
        resumed = false;
        return true;
    }

    /**
     * Reads a subscription URL off the drawing thread. Returns "<status>\n<body>", or
     * "0\n<reason>" when the request never completed, so the screen can say what
     * happened instead of the app guessing. Called from a Rust thread, never the UI one.
     */
    public String fetchSubscription(String url) {
        java.net.HttpURLConnection connection = null;
        try {
            java.net.URL parsed = new java.net.URL(url);
            String scheme = parsed.getProtocol();
            if (!"http".equals(scheme) && !"https".equals(scheme)) return "0\n\u0631\u0627\u0628\u0637 \u063a\u064a\u0631 \u0645\u062f\u0639\u0648\u0645";
            connection = (java.net.HttpURLConnection) parsed.openConnection();
            connection.setConnectTimeout(15000);
            connection.setReadTimeout(20000);
            // Redirects are followed by hand so every hop can be checked. Following them
            // automatically let an https subscription answer 302 to an http address and be
            // fetched in the clear, which is the whole rule the https-only check is for.
            connection.setInstanceFollowRedirects(false);
            connection.setRequestProperty("User-Agent", "v2rust/0.1.1");
            int status = connection.getResponseCode();
            for (int hop = 0; status >= 300 && status < 400 && hop < 3; hop++) {
                String location = connection.getHeaderField("Location");
                connection.disconnect();
                connection = null;
                if (location == null) return "0\n\u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 \u0623\u0639\u0627\u062f \u0627\u0644\u062a\u0648\u062c\u064a\u0647 \u0628\u0644\u0627 \u0639\u0646\u0648\u0627\u0646";
                java.net.URL target = new java.net.URL(parsed, location);
                if (!"https".equals(target.getProtocol())) {
                    // The one thing that must never happen: a link that answers in https and
                    // then hands the fetch to a plaintext address.
                    android.util.Log.i("v2rust-phase4", "mobile UI subscription redirect refused");
                    return "0\n\u0627\u0644\u0627\u0634\u062a\u0631\u0627\u0643 \u064a\u062d\u0648\u0651\u0644 \u0625\u0644\u0649 \u0631\u0627\u0628\u0637 \u063a\u064a\u0631 \u0645\u0623\u0645\u0646\u060c \u0648\u0644\u0646 \u064a\u064f\u062c\u0644\u0628";
                }
                parsed = target;
                connection = (java.net.HttpURLConnection) parsed.openConnection();
                connection.setConnectTimeout(15000);
                connection.setReadTimeout(20000);
                connection.setInstanceFollowRedirects(false);
                connection.setRequestProperty("User-Agent", "v2rust/0.1.1");
                status = connection.getResponseCode();
            }
            android.util.Log.i("v2rust-phase4", "mobile UI subscription http " + status);
            java.io.InputStream body = status >= 400 ? connection.getErrorStream() : connection.getInputStream();
            if (body == null) return status + "\n";
            java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int read;
            while ((read = body.read(buffer)) > 0) {
                out.write(buffer, 0, read);
                if (out.size() > 512 * 1024) break;
            }
            body.close();
            return status + "\n" + new String(out.toByteArray(), "UTF-8");
        } catch (Exception failure) {
            // The class only. A malformed URL puts the whole subscription URL in the
            // message, and that URL is the account's token; logcat is not the place for it.
            android.util.Log.i("v2rust-phase4", "mobile UI subscription error "
                + failure.getClass().getSimpleName());
            return "0\n" + failure.getClass().getSimpleName();
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    public int connectionState() {
        int active = MobileVpn.state;
        if (active != 0 && requestState != 0) requestState = 0; // the service answered
        if (active == 3) return 3;
        if (active == 0 && !MobileVpn.error.isEmpty()) return 3;
        return active == 0 ? requestState : active;
    }

    /** Whether the tunnel can be running while the user sees no notification for it. */
    public boolean notificationMissing() {
        return Build.VERSION.SDK_INT >= 33
            && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED;
    }

    private boolean notificationAsked() {
        return getSharedPreferences("v2rust", MODE_PRIVATE).getBoolean("notificationAsked", false);
    }

    private void markNotificationAsked() {
        getSharedPreferences("v2rust", MODE_PRIVATE).edit().putBoolean("notificationAsked", true).apply();
    }

    public long sessionBytes() { return MobileVpn.bytes; }

    /** Bytes received this session, or -1 before the core reports. */
    public long sessionDown() { return MobileVpn.down; }

    /** Bytes sent this session, or -1 before the core reports. */
    public long sessionUp() { return MobileVpn.up; }

    /** Per-app use for the current session, as JSON. */
    public String appUsageJson() { return AppUsage.sessionJson(); }

    /** The apps a person can open, for the per-app screen: package, label, icon. */
    public String appsJson() { return AppList.json(this); }

    /** Bottom system inset in dp, so the tab bar sits above the gesture bar. */
    public float bottomInsetDp() {
        android.view.WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        if (insets == null) return 0f;
        int bottom = 0;
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                android.view.WindowInsets.Type.systemBars() | android.view.WindowInsets.Type.systemGestures());
            bottom = bars.bottom;
        } else {
            bottom = insets.getSystemWindowInsetBottom();
        }
        return bottom / getResources().getDisplayMetrics().density;
    }

    /** Top system inset in dp, so the title clears the status bar. */
    public float topInsetDp() {
        android.view.WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        if (insets == null) return 0f;
        int top;
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = insets.getInsets(
                android.view.WindowInsets.Type.systemBars() | android.view.WindowInsets.Type.displayCutout());
            top = bars.top;
        } else {
            top = insets.getSystemWindowInsetTop();
        }
        return top / getResources().getDisplayMetrics().density;
    }

    /** Whether the device is in dark mode, for the "System" theme choice. */
    public boolean systemDark() {
        return (getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
            == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }

    /** Starts a measurement on a worker thread; poll latencyResult() for the outcome. */
    public void startLatencyTest(String link) {
        if (MobileVpn.state != 0) { latency = LatencyProbe.REFUSED; return; }
        latency = LatencyProbe.RUNNING;
        final String target = link;
        new Thread(() -> {
            int result;
            try {
                result = LatencyProbe.measure(getApplicationContext(), target);
            } catch (Throwable t) {
                result = LatencyProbe.FAILED;
            }
            latency = result;
            Log.i("v2rust-phase4", "latency probe result " + result);
        }, "v2rust-latency").start();
    }

    public int latencyResult() { return latency; }

    public void requestDisconnect() {
        runOnUiThread(() -> {
            pendingLink = null;
            requestState = 0;
            if (MobileVpn.state != 0 && MobileVpn.state != 3) {
                startService(new Intent(this,MobileVpn.class).setAction(MobileVpn.STOP));
            }
        });
    }
}
