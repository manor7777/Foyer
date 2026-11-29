package app.foyer.player;

import android.app.Activity;
import android.view.Display;
import android.view.Window;
import android.view.WindowManager;

/** The screen's refresh rates, and asking for one while a video plays. */
public class Refresh implements Runnable {
    private final Activity activity;
    private final int mode;

    private Refresh(Activity activity, int mode) {
        this.activity = activity;
        this.mode = mode;
    }

    /** "current;id:hz,id:hz" for the modes that keep the current resolution. */
    public static String modes(Activity a) {
        Display display = a.getWindowManager().getDefaultDisplay();
        Display.Mode now = display.getMode();
        StringBuilder out = new StringBuilder().append(now.getRefreshRate()).append(';');
        for (Display.Mode m : display.getSupportedModes()) {
            if (m.getPhysicalWidth() == now.getPhysicalWidth() && m.getPhysicalHeight() == now.getPhysicalHeight()) {
                out.append(m.getModeId()).append(':').append(m.getRefreshRate()).append(',');
            }
        }
        return out.toString();
    }

    /** Asks for display mode `mode` (0 = whatever the system prefers), on the UI thread. */
    public static void set(Activity a, int mode) {
        a.runOnUiThread(new Refresh(a, mode));
    }

    @Override public void run() {
        Window w = activity.getWindow();
        WindowManager.LayoutParams p = w.getAttributes();
        p.preferredDisplayModeId = mode;
        w.setAttributes(p);
    }
}
