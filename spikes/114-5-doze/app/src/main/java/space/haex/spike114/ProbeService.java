package space.haex.spike114;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;

/** The foreground service variant of the probe (type dataSync). */
public final class ProbeService extends Service {
    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("probe", "Probe", NotificationManager.IMPORTANCE_LOW));
        Notification n = new Notification.Builder(this, "probe")
                .setContentTitle("Doze probe 114")
                .setSmallIcon(android.R.drawable.stat_notify_sync)
                .build();
        startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
        Probe.get(this).start(intent.getStringExtra("relay"), intent.getStringExtra("tag"), "fgs");
        return START_NOT_STICKY;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
