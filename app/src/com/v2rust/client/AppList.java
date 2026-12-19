package com.v2rust.client;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.util.Base64;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

/**
 * The apps a person can actually open, for the per-app screen: package, label and a small
 * icon.
 *
 * <p>It asks the package manager for launcher activities through the manifest's
 * {@code <queries>} element rather than holding QUERY_ALL_PACKAGES: the screen is about apps
 * someone would route, and an app with no launcher is not one of them. The icon comes back as
 * 32x32 RGBA, base64, which is what the UI can upload as a texture without an image decoder.
 */
public final class AppList {
    private static final int ICON = 32;

    private AppList() { }

    static String json(Context ctx) {
        JSONArray out = new JSONArray();
        PackageManager pm = ctx.getPackageManager();
        List<ResolveInfo> found;
        try {
            Intent launcher = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
            found = pm.queryIntentActivities(launcher, 0);
        } catch (RuntimeException ex) {
            found = new ArrayList<>();
        }
        List<JSONObject> rows = new ArrayList<>();
        for (ResolveInfo info : found) {
            if (info == null || info.activityInfo == null) continue;
            String pkg = info.activityInfo.packageName;
            if (pkg == null || pkg.equals(ctx.getPackageName())) continue;
            try {
                JSONObject row = new JSONObject();
                row.put("package", pkg);
                CharSequence label = info.loadLabel(pm);
                row.put("label", label == null ? pkg : label.toString());
                row.put("icon", icon(pm, info));
                rows.add(row);
            } catch (Exception ignored) {
                // A package that disappears mid-read is not a reason to lose the list.
            }
        }
        Collections.sort(rows, new Comparator<JSONObject>() {
            @Override public int compare(JSONObject a, JSONObject b) {
                return a.optString("label").compareToIgnoreCase(b.optString("label"));
            }
        });
        for (JSONObject row : rows) out.put(row);
        return out.toString();
    }

    /** 32x32 RGBA of the app's icon, base64, or an empty string when it has none. */
    private static String icon(PackageManager pm, ResolveInfo info) {
        try {
            Drawable drawable = info.loadIcon(pm);
            if (drawable == null) return "";
            Bitmap bitmap = Bitmap.createBitmap(ICON, ICON, Bitmap.Config.ARGB_8888);
            Canvas canvas = new Canvas(bitmap);
            drawable.setBounds(0, 0, ICON, ICON);
            drawable.draw(canvas);
            int[] pixels = new int[ICON * ICON];
            bitmap.getPixels(pixels, 0, ICON, 0, 0, ICON, ICON);
            byte[] rgba = new byte[ICON * ICON * 4];
            for (int i = 0; i < pixels.length; i++) {
                int c = pixels[i];
                rgba[i * 4] = (byte) ((c >> 16) & 0xFF);
                rgba[i * 4 + 1] = (byte) ((c >> 8) & 0xFF);
                rgba[i * 4 + 2] = (byte) (c & 0xFF);
                rgba[i * 4 + 3] = (byte) ((c >>> 24) & 0xFF);
            }
            ByteArrayOutputStream bytes = new ByteArrayOutputStream(rgba.length);
            bytes.write(rgba, 0, rgba.length);
            return Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP);
        } catch (Throwable ex) {
            return "";
        }
    }
}
