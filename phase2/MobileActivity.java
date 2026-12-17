package com.v2rust.client.phase3;

import com.v2rust.client.Vault;

import android.app.NativeActivity;
import android.view.View;
import android.view.Window;
import android.view.WindowInsetsController;

public class MobileActivity extends NativeActivity {
    /**
     * Two markers the gate can count: a configuration change this activity absorbed
     * itself, and a destroy. Without them a run that hangs at the activity's own
     * teardown cannot say whether the system relaunched the activity or merely
     * redrew it, and the log of the last three red runs said neither.
     */
    @Override
    public void onConfigurationChanged(android.content.res.Configuration change) {
        super.onConfigurationChanged(change);
        android.util.Log.i("v2rust-phase4", "activity config change uiMode=" + change.uiMode
            + " density=" + change.densityDpi + " smallestWidth=" + change.smallestScreenWidthDp);
    }

    @Override
    protected void onDestroy() {
        // The gate needs to tell an app that finished itself from a system that took the
        // window away: net-ci83 lost its surface 0.6 s after the first frame and the log
        // could not say which. isFinishing is true when the activity finished itself,
        // isChangingConfigurations when a relaunch is on its way; false on both means the
        // system destroyed it.
        android.util.Log.i("v2rust-phase4", "activity destroyed finishing=" + isFinishing()
            + " changingConfig=" + isChangingConfigurations()
            + " state=" + (getIntent() != null ? "intent" : "none"));
        super.onDestroy();
    }

    @Override
    protected void onStop() {
        android.util.Log.i("v2rust-phase4", "activity stopped");
        super.onStop();
    }

    @Override
    public void onTrimMemory(int level) {
        android.util.Log.i("v2rust-phase4", "activity memory pressure level=" + level);
        super.onTrimMemory(level);
    }

    /** The app's own store, sealed with a key the device keeps and no backup carries. */
    public String sealState(String plain) { return Vault.seal(plain); }

    /** The plaintext of that store, or null when this device did not write it. */
    public String openState(String sealed) { return Vault.open(sealed); }

    public void applySystemTheme(boolean light, int color) {
        runOnUiThread(() -> {
            Window window = getWindow();
            window.setStatusBarColor(color);
            window.setNavigationBarColor(color);
            if (android.os.Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController controller = window.getInsetsController();
                if (controller != null) {
                    int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                        | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                    controller.setSystemBarsAppearance(light ? mask : 0, mask);
                }
            } else {
                View decor = window.getDecorView();
                int mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
                if (android.os.Build.VERSION.SDK_INT >= 26) mask |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                decor.setSystemUiVisibility((decor.getSystemUiVisibility() & ~mask) | (light ? mask : 0));
            }
        });
    }
}
