package space.haex.spike114;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.ConnectivityManager;
import android.net.Network;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.PowerManager;
import android.os.SystemClock;

import java.io.FileWriter;
import java.io.IOException;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import okhttp3.OkHttpClient;
import okhttp3.Request;
import okhttp3.Response;
import okhttp3.WebSocket;
import okhttp3.WebSocketListener;

/**
 * Spike 114 S5 (throwaway): holds one relay subscription and logs its state, the screen, Doze and
 * the time each published event takes to arrive. The relay address is never written to the log.
 */
public final class Probe {
    private static Probe instance;
    private static final Pattern SENT = Pattern.compile("sent=(\\d+) n=(\\d+)");

    private final Context context;
    private final Handler handler;
    private final OkHttpClient http = new OkHttpClient.Builder()
            .pingInterval(30, TimeUnit.SECONDS)
            .build();
    private String relay;
    private String tag;
    private WebSocket socket;
    private int attempt;

    private Probe(Context context) {
        this.context = context.getApplicationContext();
        HandlerThread thread = new HandlerThread("probe");
        thread.start();
        handler = new Handler(thread.getLooper());
    }

    public static synchronized Probe get(Context context) {
        if (instance == null) instance = new Probe(context);
        return instance;
    }

    public synchronized void log(String text) {
        String line = System.currentTimeMillis() + " up=" + SystemClock.elapsedRealtime() + " " + text + "\n";
        try (FileWriter out = new FileWriter(context.getFilesDir() + "/probe.log", true)) {
            out.write(line);
        } catch (IOException ignored) {
        }
    }

    public synchronized void start(String relay, String tag, String mode) {
        if (this.relay != null) {
            log("already running");
            return;
        }
        this.relay = relay;
        this.tag = tag;
        log("start mode=" + mode + " sdk=" + android.os.Build.VERSION.SDK_INT + " model=" + android.os.Build.MODEL);
        watch();
        handler.post(this::connect);
    }

    private void watch() {
        IntentFilter filter = new IntentFilter();
        filter.addAction(Intent.ACTION_SCREEN_ON);
        filter.addAction(Intent.ACTION_SCREEN_OFF);
        filter.addAction(Intent.ACTION_POWER_CONNECTED);
        filter.addAction(Intent.ACTION_POWER_DISCONNECTED);
        filter.addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED);
        context.registerReceiver(new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent intent) {
                PowerManager pm = c.getSystemService(PowerManager.class);
                log("system " + intent.getAction().replaceAll(".*\\.", "") + " idle=" + pm.isDeviceIdleMode());
            }
        }, filter, Context.RECEIVER_EXPORTED);
        ConnectivityManager cm = context.getSystemService(ConnectivityManager.class);
        cm.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {
            @Override public void onAvailable(Network n) { log("network available"); }
            @Override public void onLost(Network n) { log("network lost"); }
        });
    }

    private void connect() {
        attempt++;
        int mine = attempt;
        log("connect #" + mine);
        socket = http.newWebSocket(new Request.Builder().url(relay).build(), new WebSocketListener() {
            @Override
            public void onOpen(WebSocket ws, Response response) {
                log("open #" + mine);
                long since = System.currentTimeMillis() / 1000 - 5;
                ws.send("[\"REQ\",\"s\",{\"kinds\":[1059],\"#p\":[\"" + tag + "\"],\"since\":" + since + "}]");
            }

            @Override
            public void onMessage(WebSocket ws, String text) {
                long now = System.currentTimeMillis();
                if (text.startsWith("[\"EVENT\"")) {
                    Matcher m = SENT.matcher(text);
                    log(m.find() ? "event n=" + m.group(2) + " delay=" + (now - Long.parseLong(m.group(1))) + "ms" : "event (no send time)");
                } else {
                    log("relay " + text.substring(0, Math.min(60, text.length())));
                }
            }

            @Override
            public void onClosed(WebSocket ws, int code, String reason) {
                log("closed #" + mine + " code=" + code);
                retry();
            }

            @Override
            public void onFailure(WebSocket ws, Throwable t, Response response) {
                log("failure #" + mine + " " + t.getClass().getSimpleName());
                retry();
            }
        });
    }

    private void retry() {
        log("retry in 5 s");
        handler.postDelayed(this::connect, 5000);
    }
}
