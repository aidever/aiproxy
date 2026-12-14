package cn.jingproxy.vpn;

import cn.jingproxy.verge.R;

import android.app.*;
import android.content.Intent;
import android.net.VpnService;
import android.os.*;
import android.util.Log;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;

public final class JingVpnService extends VpnService {
    public static final String START = "cn.jingproxy.vpn.START", STOP = "cn.jingproxy.vpn.STOP";
    static final String DIRECT = "mode: rule\nrules:\n  - MATCH,DIRECT\n";
    private static final int NOTIFICATION = 1;
    private static volatile JingVpnService outboundOwner;
    static volatile String state = "idle";
    static volatile String error;
    static volatile String epoch;
    static volatile String reviewGeneration;
    static volatile boolean busy = false, connected = false;
    private volatile boolean requestedStop;
    private static final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler ui = new Handler(Looper.getMainLooper());
    private ParcelFileDescriptor device;
    private volatile boolean dead;
    private static native int startEngine(int fd, String sandbox, byte[] config);
    private static native void stopEngine();
    static native byte[] engineSnapshot(int kind);
    static native int engineSelect(byte[] request);
    static native int engineReplaceReviewedRules(byte[] request);

    public static boolean protectOutbound(int fd) {
        JingVpnService owner = outboundOwner;
        return owner != null && !owner.requestedStop && owner.protect(fd);
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        String action = intent == null ? "" : intent.getAction();
        if (STOP.equals(action)) { requestStop(); return START_NOT_STICKY; }
        if (!START.equals(action) || VpnService.prepare(this) != null) {
            state = "cancelled"; stopSelf(); return START_NOT_STICKY;
        }
        if (busy || connected) return START_NOT_STICKY;
        try {
            startForeground(NOTIFICATION, notification(getString(R.string.jing_vpn_starting)));
        } catch (RuntimeException e) {
            error = "foreground-service"; state = "error"; stopSelf(); return START_NOT_STICKY;
        }
        requestedStop = false;
        busy = true;
        error = null; state = "starting";
        worker.execute(this::connect);
        return START_NOT_STICKY;
    }

    private void connect() {
        String failure = null;
        try {
            byte[] data = VpnProfiles.readActive(this);
            if (data == null) data = DIRECT.getBytes(StandardCharsets.UTF_8);
            System.loadLibrary("jingvpn");
            if (requestedStop) return;
            device = new Builder().setSession(getString(R.string.jing_vpn_name)).setMtu(1500)
                .addAddress("172.19.0.1", 30).addAddress("fd26:5a22:b37f::1", 126)
                .addRoute("0.0.0.0", 0).addRoute("::", 0).addDnsServer("172.19.0.2")
                .setBlocking(false).establish();
            if (device == null) throw new IOException("VPN establish failed");
            if (requestedStop) return;
            outboundOwner = this;
            int result = startEngine(device.getFd(), getFilesDir().getAbsolutePath(), data);
            if (result != 0) failure = result == 2 ? "invalid-profile" : "engine-start";
            if (failure != null || requestedStop) return;
            byte[] reviewed = VpnProfiles.readReviewedRules(this);
            if (reviewed != null && engineReplaceReviewedRules(reviewed) != 0) {
                failure = "invalid-profile";
                return;
            }
            final String nextEpoch = UUID.randomUUID().toString();
            ui.post(() -> {
                if (dead || requestedStop) return;
                epoch = nextEpoch; reviewGeneration = UUID.randomUUID().toString(); connected = true; busy = false; state = "running";
                getSystemService(NotificationManager.class).notify(NOTIFICATION, notification(getString(R.string.jing_vpn_connected)));
            });
            return;
        } catch (Exception | LinkageError e) {
            Log.w("JingVpn", "Startup failed: " + e.getClass().getSimpleName());
            failure = "engine-start";
        } finally {
            if (failure != null) {
                final String message = failure;
                shutdownTunnel();
                ui.post(() -> { error = message; finishService("error"); });
            }
        }
    }

    private Notification notification(String text) {
        final String channel = "active_vpn";
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(channel, getString(R.string.jing_vpn_name), NotificationManager.IMPORTANCE_LOW));
        Intent activity = getPackageManager().getLaunchIntentForPackage(getPackageName());
        PendingIntent open = activity == null ? null : PendingIntent.getActivity(this, 1, activity, PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(this, 2, new Intent(this, JingVpnService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this, channel).setContentTitle(getString(R.string.jing_vpn_name)).setContentText(text)
            .setSmallIcon(android.R.drawable.ic_lock_lock).setContentIntent(open)
            .setOngoing(true).addAction(new Notification.Action.Builder(null, getString(R.string.jing_vpn_stop), stop).build()).build();
    }

    private void shutdownTunnel() {
        if (outboundOwner == this) { stopEngine(); outboundOwner = null; }
        if (device != null) { try { device.close(); } catch (IOException ignored) {} device = null; }
    }

    private void finishService(String message) {
        if (!dead) {
            state = message; connected = false; busy = false; stopForeground(STOP_FOREGROUND_REMOVE); stopSelf();
        }
    }

    private void requestStop() {
        if (requestedStop || dead) return;
        requestedStop = true; epoch = null; reviewGeneration = null; busy = true; state = "stopping";
        worker.execute(() -> { shutdownTunnel(); ui.post(() -> finishService("idle")); });
    }

    @Override public void onRevoke() { ui.post(this::requestStop); }
    @Override public void onDestroy() {
        dead = true; requestedStop = true; epoch = null; reviewGeneration = null;
        connected = false; busy = false;
        if (state.equals("stopping") || state.equals("running") || state.equals("starting")) state = "idle";
        worker.execute(this::shutdownTunnel);
        super.onDestroy();
    }
}
