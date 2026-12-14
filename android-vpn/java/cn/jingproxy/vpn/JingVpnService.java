package cn.jingproxy.vpn;

import android.app.*;
import android.content.Intent;
import android.net.VpnService;
import android.os.*;
import android.util.Log;
import java.io.*;
import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;

public final class JingVpnService extends VpnService {
    public static final String START = "cn.jingproxy.vpn.START", STOP = "cn.jingproxy.vpn.STOP";
    static final String DIRECT = "mode: rule\nrules:\n  - MATCH,DIRECT\n";
    private static final int NOTIFICATION = 1;
    private static volatile JingVpnService outboundOwner;
    static volatile String state = "未连接";
    static volatile boolean busy = false, connected = false;
    private volatile boolean requestedStop;
    private static final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler ui = new Handler(Looper.getMainLooper());
    private ParcelFileDescriptor device;
    private volatile boolean dead;
    private static native int startEngine(int fd, String sandbox, byte[] config);
    private static native void stopEngine();

    public static boolean protectOutbound(int fd) {
        JingVpnService owner = outboundOwner;
        return owner != null && !owner.requestedStop && owner.protect(fd);
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        String action = intent == null ? "" : intent.getAction();
        if (STOP.equals(action)) { requestStop(); return START_NOT_STICKY; }
        if (!START.equals(action) || VpnService.prepare(this) != null) {
            state = "未获 Android VPN 授权"; stopSelf(); return START_NOT_STICKY;
        }
        if (busy || connected) return START_NOT_STICKY;
        try {
            startForeground(NOTIFICATION, notification("正在连接"));
        } catch (RuntimeException e) {
            state = "Android 无法启动 VPN 前台服务"; stopSelf(); return START_NOT_STICKY;
        }
        requestedStop = false;
        busy = true;
        state = "正在连接";
        worker.execute(this::connect);
        return START_NOT_STICKY;
    }

    private void connect() {
        String failure = null;
        try {
            byte[] data;
            File profile = new File(getFilesDir(), "profile.yaml");
            if (profile.exists()) {
                long size = profile.length();
                if (size < 1 || size > 1048576) throw new IOException("profile exceeds limit");
                data = Files.readAllBytes(profile.toPath());
                if (data.length == 0 || data.length > 1048576) throw new IOException("profile exceeds limit");
            } else data = DIRECT.getBytes(StandardCharsets.UTF_8);
            System.loadLibrary("jingvpn");
            if (requestedStop) return;
            device = new Builder().setSession("径 VPN").setMtu(1500)
                .addAddress("172.19.0.1", 30).addAddress("fd26:5a22:b37f::1", 126)
                .addRoute("0.0.0.0", 0).addRoute("::", 0).addDnsServer("172.19.0.2")
                .setBlocking(false).establish();
            if (device == null) throw new IOException("VPN establish failed");
            if (requestedStop) return;
            outboundOwner = this;
            int result = startEngine(device.getFd(), getFilesDir().getAbsolutePath(), data);
            if (result != 0) failure = result == 2 ? "配置无效，未连接" : "Mihomo 数据面启动失败";
            if (failure != null || requestedStop) return;
            ui.post(() -> {
                if (dead || requestedStop) return;
                connected = true; busy = false; state = "VPN 已连接";
                getSystemService(NotificationManager.class).notify(NOTIFICATION, notification(state));
            });
            return;
        } catch (Exception | LinkageError e) {
            Log.w("JingVpn", "Startup failed: " + e.getClass().getSimpleName());
            failure = "VPN 无法启动";
        } finally {
            if (failure != null) {
                final String message = failure;
                shutdownTunnel();
                ui.post(() -> finishService(message));
            }
        }
    }

    private Notification notification(String text) {
        final String channel = "active_vpn";
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(channel, "径 VPN 状态", NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(this, 1, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(this, 2, new Intent(this, JingVpnService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this, channel).setContentTitle("径 VPN").setContentText(text)
            .setSmallIcon(android.R.drawable.ic_lock_lock).setContentIntent(open)
            .setOngoing(true).addAction(android.R.drawable.ic_media_pause, "停止 VPN", stop).build();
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
        requestedStop = true; busy = true; state = "正在停止";
        worker.execute(() -> { shutdownTunnel(); ui.post(() -> finishService("未连接")); });
    }

    @Override public void onRevoke() { ui.post(this::requestStop); }
    @Override public void onDestroy() {
        dead = true; requestedStop = true;
        connected = false; busy = false;
        if (state.equals("正在停止") || state.equals("VPN 已连接") || state.equals("正在连接")) state = "未连接";
        worker.execute(this::shutdownTunnel);
        super.onDestroy();
    }
}
