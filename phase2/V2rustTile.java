package com.v2rust.client;

import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

/**
 * The tunnel as a Quick Settings tile, so the daily loop is one tap instead of opening a
 * 65 MB native window.
 *
 * <p>Four states, and only four, because a tile that lies is worse than no tile: off,
 * connecting, on, and "needs the app" - which covers the three things only the app can
 * settle, the system's consent, an unreadable store, and no selected node. In that last
 * state the tile says why in its subtitle and opens the app, rather than collapsing with
 * nothing happening.
 *
 * <p>Nothing here starts {@link ConnectedActivity}: the tile starts the service through
 * {@link Tunnel}, and opening the app goes to the launcher.
 */
public class V2rustTile extends TileService {
    private static final int NEEDS_APP = 3;

    /**
     * The instance the platform is using right now, so a state change can reach a tile that is
     * already listening. Asking the platform for a listening pass does nothing in that case -
     * the tile only re-reads the service in onStartListening - so a tile on screen kept its old
     * state until it was next shown. net-ci101 measured exactly that: the tunnel stopped, the
     * tile published neither stopping nor off, and the shade was open the whole time.
     */
    private static volatile V2rustTile live;

    @Override public void onStartListening() {
        super.onStartListening();
        live = this;
        refresh();
    }

    @Override public void onDestroy() {
        if (live == this) live = null;
        super.onDestroy();
    }

    /**
     * One call from the service on every state it publishes: repaint the tile if it is on
     * screen, and otherwise ask the platform for the listening pass that will repaint it.
     */
    public static void push(android.content.Context ctx) {
        V2rustTile tile = live;
        if (tile == null) {
            if (ctx != null) requestListening(ctx);
            return;
        }
        new android.os.Handler(android.os.Looper.getMainLooper()).post(tile::refresh);
    }

    @Override public void onClick() {
        super.onClick();
        int state = MobileVpn.state;
        if (state == 1 || state == 2 || state == 4) {
            Tunnel.stop(this);
            setState(1, "\u062c\u0627\u0631\u064d \u0627\u0644\u0625\u064a\u0642\u0627\u0641");
            return;
        }
        int result = Tunnel.startSelected(this);
        if (result == Tunnel.NEEDS_APP) {
            // The reason is the app's to explain; the tile says it once and hands over.
            setState(NEEDS_APP, Tunnel.reason);
            openApp();
            return;
        }
        if (result == Tunnel.RUNNING) {
            refresh();
            return;
        }
        setState(1, "\u062c\u0627\u0631\u064d \u0627\u0644\u0627\u062a\u0635\u0627\u0644");
        requestListening();
    }

    // The platform gives a TileService no long-press callback: a long press on a tile is the
    // system's own gesture and opens the app's info page. There is nothing to override, so the
    // tile opens the app where it must (the needs-the-app state) and the notification's
    // action is the named way in.

    /** Called by the service whenever the state changes, so the tile follows the app in 1 s. */
    public static void requestListening(android.content.Context ctx) {
        try {
            TileService.requestListeningState(ctx,
                new ComponentName(ctx, V2rustTile.class));
        } catch (RuntimeException ignored) {
            // A build without the tile (or a system without Quick Settings) has nothing to
            // listen: the call is best effort and must never break the service.
        }
    }

    private void requestListening() {
        try {
            requestListeningState(getApplicationContext(),
                new ComponentName(this, V2rustTile.class));
        } catch (RuntimeException ignored) {
        }
    }

    private void refresh() {
        int state = MobileVpn.state;
        switch (state) {
            case 1:
                setState(1, "\u062c\u0627\u0631\u064d \u0627\u0644\u0627\u062a\u0635\u0627\u0644");
                break;
            case 2:
                setState(2, "\u0645\u062a\u0635\u0644");
                break;
            case 4:
                setState(1, "\u062c\u0627\u0631\u064d \u0627\u0644\u0625\u064a\u0642\u0627\u0641");
                break;
            case 3:
                setState(NEEDS_APP, MobileVpn.error == null || MobileVpn.error.isEmpty()
                    ? "\u062e\u0637\u0623" : MobileVpn.error);
                break;
            default:
                setState(0, "\u063a\u064a\u0631 \u0645\u062a\u0635\u0644");
                break;
        }
    }

    /** One place that turns a state number into the tile's label, icon and clickability. */
    private void setState(int which, String subtitle) {
        Tile tile = getQsTile();
        if (tile == null) return;
        tile.setState(which == 0 ? Tile.STATE_INACTIVE
            : which == 2 ? Tile.STATE_ACTIVE
            : which == NEEDS_APP ? Tile.STATE_UNAVAILABLE
            : Tile.STATE_INACTIVE);
        tile.setLabel("v2rust");
        if (Build.VERSION.SDK_INT >= 29) tile.setSubtitle(subtitle == null ? "" : subtitle);
        tile.setIcon(Icon.createWithResource(this,
            which == 2 ? android.R.drawable.ic_lock_lock : android.R.drawable.ic_lock_idle_lock));
        tile.updateTile();
        // What the tile published, in one line: a gate can then check that the tile itself
        // went connecting then on, rather than trusting the label it drew.
        android.util.Log.i("v2rust-phase4", "mobile UI tile state " + which + " "
            + (subtitle == null ? "" : subtitle));
    }

    private void openApp() {
        Intent launch = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (launch == null) return;
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            if (Build.VERSION.SDK_INT >= 34) {
                PendingIntent pending = PendingIntent.getActivity(this, 0, launch,
                    PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
                startActivityAndCollapse(pending);
            } else {
                startActivityAndCollapse(launch);
            }
        } catch (RuntimeException ex) {
            android.util.Log.w("v2rust-phase4",
                "tile could not open the app: " + ex.getClass().getSimpleName());
        }
    }
}
