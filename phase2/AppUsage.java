package com.v2rust.client;

import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.net.TrafficStats;
import android.util.Log;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Per-app data use for one session.
 *
 * The system keeps cumulative byte counters per UID since boot. We snapshot every
 * installed app's counters when the tunnel comes up and diff them on read, so the
 * numbers are what each app moved during the session. No extra permission is needed
 * and no socket is inspected.
 */
public final class AppUsage {
    private static Map<Integer, long[]> base;
    private static Map<Integer, String[]> names;
    private static boolean announced;

    private AppUsage() { }

    static synchronized void reset(Context ctx) {
        PackageManager pm = ctx.getPackageManager();
        Map<Integer, long[]> snap = new HashMap<>();
        Map<Integer, String[]> labels = new HashMap<>();
        List<ApplicationInfo> apps;
        try {
            apps = pm.getInstalledApplications(0);
        } catch (RuntimeException e) {
            apps = new ArrayList<>();
        }
        for (ApplicationInfo info : apps) {
            if (snap.containsKey(info.uid)) continue;
            long rx = TrafficStats.getUidRxBytes(info.uid);
            long tx = TrafficStats.getUidTxBytes(info.uid);
            snap.put(info.uid, new long[]{rx < 0 ? 0 : rx, tx < 0 ? 0 : tx});
            labels.put(info.uid, new String[]{labelOf(pm, info), info.packageName});
        }
        base = snap;
        names = labels;
        announced = false;
        Log.i("v2rust-phase4", "per-app usage baseline: " + snap.size() + " uids");
    }

    private static String labelOf(PackageManager pm, ApplicationInfo info) {
        try {
            CharSequence text = pm.getApplicationLabel(info);
            if (text != null && text.length() > 0) return text.toString();
        } catch (RuntimeException ignored) { }
        return info.packageName;
    }

    private static void quote(StringBuilder out, String value) {
        out.append('"');
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            if (c == '"' || c == '\\') out.append('\\').append(c);
            else if (c == '\n') out.append(' ');
            else out.append(c);
        }
        out.append('"');
    }

    /** JSON array of {uid, bytes, pkg, label}, biggest first. */
    static synchronized String sessionJson() {
        try {
            return build();
        } catch (Throwable t) {
            Log.e("v2rust-phase4", "per-app usage failed: " + t.getClass().getSimpleName());
            return "[]";
        }
    }

    private static String build() {
        Map<Integer, long[]> start = base;
        if (start == null) return "[]";
        Map<Integer, String[]> labels = names;
        StringBuilder out = new StringBuilder("[");
        boolean first = true;
        int counted = 0;
        for (Map.Entry<Integer, long[]> entry : start.entrySet()) {
            int uid = entry.getKey();
            long rx = TrafficStats.getUidRxBytes(uid);
            long tx = TrafficStats.getUidTxBytes(uid);
            if (rx < 0 || tx < 0) continue;
            long delta = Math.max(0, rx - entry.getValue()[0]) + Math.max(0, tx - entry.getValue()[1]);
            if (delta <= 0) continue;
            String[] meta = labels == null ? null : labels.get(uid);
            String pkg = meta == null ? "" : meta[1];
            String name = meta == null ? ("UID " + uid) : meta[0];
            if (!first) out.append(',');
            first = false;
            counted++;
            out.append("{\"uid\":").append(uid).append(",\"bytes\":").append(delta).append(",\"pkg\":");
            quote(out, pkg);
            out.append(",\"label\":");
            quote(out, name);
            out.append('}');
        }
        if (!announced && counted > 0) {
            announced = true;
            Log.i("v2rust-phase4", "per-app usage: " + counted + " apps counted");
        }
        return out.append(']').toString();
    }
}
