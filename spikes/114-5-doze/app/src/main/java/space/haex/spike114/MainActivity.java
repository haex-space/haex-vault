package space.haex.spike114;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.widget.TextView;

/** Started by adb with the extras relay, tag and mode (fgs or plain). */
public final class MainActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent in = getIntent();
        String relay = in.getStringExtra("relay");
        String tag = in.getStringExtra("tag");
        String mode = in.getStringExtra("mode");
        TextView view = new TextView(this);
        if (relay == null || tag == null) {
            view.setText("start with: am start -n space.haex.spike114/.MainActivity --es relay … --es tag … --es mode fgs|plain");
        } else if ("fgs".equals(mode)) {
            Intent service = new Intent(this, ProbeService.class).putExtra("relay", relay).putExtra("tag", tag);
            startForegroundService(service);
            view.setText("probe running as a foreground service");
        } else {
            Probe.get(this).start(relay, tag, "plain");
            view.setText("probe running without a service");
        }
        setContentView(view);
    }
}
