package cn.jingproxy.vpn.probe;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import java.net.HttpURLConnection;
import java.net.Proxy;
import java.net.URL;
import java.nio.charset.StandardCharsets;

public final class Probe extends Activity {
    private static final String TAG = "JingVpnProbe";
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        final String phase = getIntent().getStringExtra("phase");
        if (!"pre".equals(phase) && !"vpn".equals(phase) && !"after".equals(phase)) { finish(); return; }
        new Thread(() -> {
            boolean block = phase.equals("vpn");
            boolean ok = false;
            boolean allow = false;
            boolean denied = false;
            for (int i = 0; i < 8; i++) {
                allow = request(18443, "allowed");
                denied = request(18444, "blocked");
                ok = allow && denied != block;
                if (ok) break;
                try { Thread.sleep(300L); } catch (InterruptedException e) { break; }
            }
            Log.i(TAG, phase + " " + (ok ? "PASS" : "FAIL") + " allow=" + allow + " second=" + denied);
            runOnUiThread(this::finish);
        }, "probe").start();
    }
    private static boolean request(int port, String expected) {
        HttpURLConnection client = null;
        try {
            client = (HttpURLConnection) new URL("http://10.0.2.2:" + port + "/probe").openConnection(Proxy.NO_PROXY);
            client.setConnectTimeout(1600);
            client.setReadTimeout(1600);
            client.setInstanceFollowRedirects(false);
            try (java.io.InputStream in = client.getInputStream()) {
                byte[] bytes = new byte[expected.length()];
                new java.io.DataInputStream(in).readFully(bytes);
                return client.getResponseCode() == 200 && in.read() == -1
                    && expected.equals(new String(bytes, StandardCharsets.US_ASCII));
            }
        } catch (Exception e) { return false; }
        finally { if (client != null) client.disconnect(); }
    }
}
