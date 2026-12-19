package com.v2rust.client;

import android.content.Context;
import android.content.Intent;
import android.net.VpnService;
import android.os.Build;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * The one place a tunnel is started from, so the app and the Quick Settings tile cannot
 * drift apart.
 *
 * <p>Two ways in, one path: {@link #startWith} takes a link the caller already knows, and
 * {@link #startSelected} resolves the selection from the sealed store and hands it to the
 * same method. Everything that decides whether a start can happen at all - the consent the
 * system must have given, the store being readable, a node being selected - lives here, so a
 * tile that cannot start says the same reason the app would.
 *
 * <p>The tile runs with no activity and, after the process is killed, with no Rust UI at all,
 * which is why this reads the store itself: the selection is in the sealed blob, and
 * {@link Vault#open} is the same key the app writes it with.
 */
public final class Tunnel {
    /** The start was asked for; the service is bringing the tunnel up. */
    public static final int STARTED = 0;
    /** Nothing to start from, or the system has not been asked for consent yet. */
    public static final int NEEDS_APP = 1;
    /** A tunnel is already running or on its way. */
    public static final int RUNNING = 2;
    /** Why {@link #NEEDS_APP} was returned, in the user's words. */
    public static volatile String reason = "";

    private Tunnel() {}

    /** Start with a link the caller holds, which is what the app does. */
    public static int startWith(Context ctx, String link, boolean ipv6) {
        return startWith(ctx, link, ipv6, 0, "");
    }

    /**
     * The same start, carrying the per-app routing: mode 0 every app, 1 every app except the
     * listed ones, 2 only the listed ones, and the packages as one newline-joined string.
     */
    public static int startWith(Context ctx, String link, boolean ipv6, int mode, String packages) {
        if (link == null || link.trim().isEmpty()) return needsApp("\u0644\u0627 \u064a\u0648\u062c\u062f \u062e\u0627\u062f\u0645 \u0645\u062e\u062a\u0627\u0631.");
        if (MobileVpn.state == 1 || MobileVpn.state == 2 || MobileVpn.state == 4) return RUNNING;
        try {
            Intent prompt = VpnService.prepare(ctx);
            if (prompt != null) {
                // The system has not been told this app may run a VPN, and only an activity
                // can ask. The tile opens the app for this and says why.
                return needsApp("\u064a\u062d\u062a\u0627\u062c \u0627\u0644\u062a\u0637\u0628\u064a\u0642 \u0644\u0637\u0644\u0628 \u0625\u0630\u0646 VPN.");
            }
        } catch (RuntimeException ex) {
            Log.w("v2rust-phase4", "vpn prepare failed: " + ex.getClass().getSimpleName());
            return needsApp("\u062a\u0639\u0630\u0651\u0631 \u0627\u0644\u062a\u062d\u0642\u0642 \u0645\u0646 \u0625\u0630\u0646 VPN.");
        }
        Intent start = new Intent(ctx, MobileVpn.class).setAction(MobileVpn.START)
            .putExtra("link", link).putExtra("ipv6", ipv6)
            .putExtra("mode", mode).putExtra("packages", packages == null ? "" : packages);
        try {
            if (Build.VERSION.SDK_INT >= 26) ctx.startForegroundService(start);
            else ctx.startService(start);
        } catch (RuntimeException ex) {
            Log.e("v2rust-phase4", "vpn start refused: " + ex.getClass().getSimpleName());
            return needsApp("\u062a\u0639\u0630\u0651\u0631 \u062a\u0634\u063a\u064a\u0644 \u0627\u0644\u0646\u0641\u0642.");
        }
        return STARTED;
    }

    /** Start with whatever the store says is selected, which is what the tile does. */
    public static int startSelected(Context ctx) {
        Selection picked = selection(ctx);
        if (picked == null) return needsApp(reason.isEmpty() ? "\u0644\u0627 \u064a\u0648\u062c\u062f \u062e\u0627\u062f\u0645 \u0645\u062e\u062a\u0627\u0631." : reason);
        return startWith(ctx, picked.link, picked.ipv6, picked.mode, picked.packages);
    }

    /** Stop through the same service action the notification's stop control uses. */
    public static void stop(Context ctx) {
        try {
            ctx.startService(new Intent(ctx, MobileVpn.class).setAction(MobileVpn.STOP));
        } catch (RuntimeException ex) {
            Log.w("v2rust-phase4", "vpn stop refused: " + ex.getClass().getSimpleName());
        }
    }

    private static int needsApp(String why) {
        reason = why;
        return NEEDS_APP;
    }

    /** What the store says: the selected node's link, and the IPv6 switch beside it. */
    private static final class Selection {
        final String link;
        final boolean ipv6;
        final int mode;
        final String packages;
        Selection(String link, boolean ipv6, int mode, String packages) {
            this.link = link; this.ipv6 = ipv6; this.mode = mode; this.packages = packages;
        }
    }

    private static Selection selection(Context ctx) {
        File file = new File(ctx.getFilesDir(), "phase3-ui.json");
        if (!file.isFile()) {
            reason = "\u0644\u0627 \u062a\u0648\u062c\u062f \u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0645\u062d\u0641\u0648\u0638\u0629.";
            return null;
        }
        try {
            String sealed = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
            String plain = Vault.open(sealed);
            if (plain == null) {
                reason = "\u062a\u0639\u0630\u0651\u0631 \u0641\u062a\u062d \u0627\u0644\u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0627\u0644\u0645\u062d\u0641\u0648\u0638\u0629.";
                return null;
            }
            JSONObject state = new JSONObject(plain);
            JSONArray servers = state.optJSONArray("servers");
            if (servers == null || servers.length() == 0) {
                reason = "\u0644\u0627 \u064a\u0648\u062c\u062f \u062e\u0627\u062f\u0645 \u0645\u062d\u0641\u0648\u0638.";
                return null;
            }
            int selected = state.optInt("selected", 0);
            if (selected < 0 || selected >= servers.length()) selected = 0;
            String link = servers.optJSONObject(selected).optString("raw", "");
            if (link.isEmpty()) {
                // The app keeps example-only rows out of the store, so an empty link here is
                // a store this build cannot use rather than a node it can dial.
                reason = "\u0644\u0627 \u064a\u0648\u062c\u062f \u062e\u0627\u062f\u0645 \u0645\u062e\u062a\u0627\u0631.";
                return null;
            }
            // The per-app routing travels with the selection: a tile tap starts the tunnel the
            // same way the app does, so it must carry the same filter.
            int mode = state.optInt("per_app_mode", 0);
            StringBuilder packages = new StringBuilder();
            org.json.JSONArray list = state.optJSONArray("per_app");
            if (list != null) {
                for (int i = 0; i < list.length(); i++) {
                    String name = list.optString(i, "");
                    if (name.isEmpty()) continue;
                    if (packages.length() > 0) packages.append('\n');
                    packages.append(name);
                }
            }
            return new Selection(link, state.optBoolean("ipv6", false), mode, packages.toString());
        } catch (Exception ex) {
            Log.w("v2rust-phase4", "store unreadable for the tile: " + ex.getClass().getSimpleName());
            reason = "\u062a\u0639\u0630\u0651\u0631 \u0641\u062a\u062d \u0627\u0644\u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0627\u0644\u0645\u062d\u0641\u0648\u0638\u0629.";
            return null;
        }
    }
}
