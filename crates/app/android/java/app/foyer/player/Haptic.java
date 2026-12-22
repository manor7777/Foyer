package app.foyer.player;

import android.app.Activity;
import android.os.Build;
import android.view.HapticFeedbackConstants;
import android.view.View;

/**
 * A light haptic tick from the UI thread, using the window's own view so no permission is needed (and the
 * system's "touch feedback" setting still applies). Kinds: 0 tick, 1 confirm, 2 heavy, 3 one of
 * many in quick succession (softer), 4 one step of a dial. Older versions get the nearest effect they have.
 */
public class Haptic implements Runnable {
    private final Activity activity;
    private final int kind;

    private Haptic(Activity activity, int kind) {
        this.activity = activity;
        this.kind = kind;
    }

    public static void fire(Activity activity, int kind) {
        activity.runOnUiThread(new Haptic(activity, kind));
    }

    @Override public void run() {
        try {
            View v = activity.getWindow().getDecorView();
            int c;
            if (kind == 4 && Build.VERSION.SDK_INT >= 34) {
                c = HapticFeedbackConstants.SEGMENT_TICK;
            } else if (kind == 3 && Build.VERSION.SDK_INT >= 34) {
                c = HapticFeedbackConstants.SEGMENT_FREQUENT_TICK;
            } else if (kind == 3 && Build.VERSION.SDK_INT >= 27) {
                c = HapticFeedbackConstants.TEXT_HANDLE_MOVE;
            } else if (kind == 2) {
                c = HapticFeedbackConstants.LONG_PRESS;
            } else if (kind == 1) {
                c = Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.CONFIRM : HapticFeedbackConstants.VIRTUAL_KEY;
            } else {
                c = Build.VERSION.SDK_INT >= 21 ? HapticFeedbackConstants.CLOCK_TICK : HapticFeedbackConstants.KEYBOARD_TAP;
            }
            v.performHapticFeedback(c);
        } catch (Throwable ignored) {
        }
    }
}
