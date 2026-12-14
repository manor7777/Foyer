package app.foyer.player;

import android.app.Activity;
import android.os.Build;
import android.view.WindowManager;

/**
 * Lets the window draw into the area around a camera notch (display cutout) instead of leaving a black strip
 * there. The app keeps its content clear of the cutout using the safe-area inset Slint reports.
 */
public class Cutout implements Runnable {
    private final Activity activity;

    private Cutout(Activity activity) {
        this.activity = activity;
    }

    public static void apply(Activity activity) {
        activity.runOnUiThread(new Cutout(activity));
    }

    @Override public void run() {
        try {
            if (Build.VERSION.SDK_INT >= 28) {
                WindowManager.LayoutParams lp = activity.getWindow().getAttributes();
                // 1 = LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES, 3 = ALWAYS (API 30+, also covers landscape long edges)
                lp.layoutInDisplayCutoutMode = Build.VERSION.SDK_INT >= 30 ? 3 : 1;
                activity.getWindow().setAttributes(lp);
            }
        } catch (Throwable ignored) {
        }
    }
}
