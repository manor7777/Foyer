package app.foyer.player;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;

/**
 * Checks for notifications while Foyer is closed. Android runs it every so often (never more than every
 * 15 minutes, and later when the device is saving power). The checking itself is Foyer's own Rust code.
 * The job is not kept across a restart of the device (that needs another permission): opening Foyer once
 * schedules it again.
 */
public class NotifyJob extends JobService implements Runnable {
    private static final int ID = 1;
    private JobParameters params;

    /** Every `minutes`, or not at all when it is 0. Rescheduling would restart the wait, so only on a change. */
    public static void schedule(Context c, long minutes) {
        JobScheduler scheduler = (JobScheduler) c.getSystemService(Context.JOB_SCHEDULER_SERVICE);
        if (minutes <= 0) {
            scheduler.cancel(ID);
            return;
        }
        long every = Math.max(15, minutes) * 60000L;
        JobInfo pending = scheduler.getPendingJob(ID);
        if (pending != null && pending.getIntervalMillis() == every) {
            return;
        }
        scheduler.schedule(new JobInfo.Builder(ID, new ComponentName(c, NotifyJob.class))
                .setPeriodic(every)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .build());
    }

    @Override public boolean onStartJob(JobParameters p) {
        params = p;
        new Thread(this, "foyer-notify").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters p) {
        return false;
    }

    @Override public void run() {
        try {
            System.loadLibrary("foyer");
            check(getApplicationContext());
        } catch (Throwable e) {
            android.util.Log.w("Foyer", "background check failed", e);
        } finally {
            jobFinished(params, false);
        }
    }

    private static native void check(Context context);
}
