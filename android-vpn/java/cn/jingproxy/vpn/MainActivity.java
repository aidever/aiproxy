package cn.jingproxy.vpn;
import android.app.Activity;
import android.content.Intent;
import android.content.ActivityNotFoundException;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.VpnService;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.nio.file.*;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    private static final int CONSENT = 7, IMPORT = 8;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private TextView state, profile, detail;
    private Button primary, choose, reset;
    private boolean importing;
    private final java.util.concurrent.ExecutorService io = Executors.newSingleThreadExecutor();
    private final int background = Color.rgb(238,245,240), ink = Color.rgb(25,49,42),
        muted = Color.rgb(81,108,99), green = Color.rgb(34,99,77);

    private int dp(float n) { return Math.round(n * getResources().getDisplayMetrics().density); }
    private GradientDrawable fill(int color, int radius) {
        GradientDrawable d = new GradientDrawable(); d.setColor(color); d.setCornerRadius(dp(radius)); return d;
    }
    private TextView line(String text, int size, int color, boolean bold) {
        TextView v = new TextView(this); v.setText(text); v.setTextSize(size); v.setTextColor(color);
        if (bold) v.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        v.setLineSpacing(dp(4), 1); return v;
    }
    private void add(LinearLayout parent, View v, int margin) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, -2); p.topMargin = dp(margin); parent.addView(v, p);
    }
    private Button button(String text, int color, int bg) {
        Button b = new Button(this); b.setAllCaps(false); b.setText(text); b.setTextSize(16);
        b.setTextColor(color); b.setMinHeight(dp(52)); b.setBackgroundTintList(ColorStateList.valueOf(bg));
        b.setBackground(fill(bg, 17)); return b;
    }
    @Override public void onCreate(Bundle bundle) {
        super.onCreate(bundle);
        getWindow().setStatusBarColor(background);
        ScrollView scroll = new ScrollView(this); scroll.setFillViewport(true); scroll.setBackgroundColor(background);
        scroll.setOnApplyWindowInsetsListener((v, w) -> {
            v.setPadding(w.getSystemWindowInsetLeft(), w.getSystemWindowInsetTop(), w.getSystemWindowInsetRight(), w.getSystemWindowInsetBottom()); return w;
        });
        LinearLayout body = new LinearLayout(this); body.setOrientation(LinearLayout.VERTICAL); body.setPadding(dp(24), dp(28), dp(24), dp(28)); scroll.addView(body);
        add(body, line("径  /  ANDROID VPN", 13, green, true), 5);
        add(body, line("让连接走对路径", 30, ink, true), 12);
        add(body, line("Android VPN · Mihomo 数据面测试版", 14, muted, false), 8);
        LinearLayout card = new LinearLayout(this); card.setOrientation(LinearLayout.VERTICAL); card.setPadding(dp(20),dp(22),dp(20),dp(22)); card.setBackground(fill(Color.WHITE, 24)); add(body, card, 28);
        add(card,line("连接状态",13,muted,true),0);
        state = line("未连接",24,ink,true); add(card,state,6);
        detail = line("启动前会由 Android 请求 VPN 权限。", 14, muted, false); add(card, detail,8);
        primary = button("启动 VPN",Color.WHITE,green); add(card,primary,22);
        add(body,line("本机规则",17,ink,true),28);
        profile = line("",14,muted,false); add(body,profile,6);
        choose = button("导入本地 YAML",green,Color.rgb(216,234,224)); add(body,choose,10);
        reset = button("恢复内置直连",green,background); add(body,reset,4);
        reset.setOnClickListener(v -> new android.app.AlertDialog.Builder(this).setMessage("删除本机导入的规则，恢复内置直连？").setNegativeButton("取消",null).setPositiveButton("恢复",(d,w) -> {
            File file = new File(getFilesDir(),"profile.yaml");
            showDetail(!file.exists() || file.delete() ? "已恢复内置直连" : "无法删除本地规则");
        }).show());
        add(body,line("内置仅直连。导入可信配置后，符合代理规则的流量才会走节点。内置 DNS 使用 1.1.1.1 和 9.9.9.9。",13,muted,false),12);
        primary.setOnClickListener(v -> toggle());
        choose.setOnClickListener(v -> {
            if (importing || JingVpnService.connected || JingVpnService.busy) return;
            showDetail(null);
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
            try { startActivityForResult(pick,IMPORT); } catch (ActivityNotFoundException e) { showDetail("无法打开系统文件选择器"); }
        });
        setContentView(scroll);
    }
    private String feedback;
    private void showDetail(String text) { feedback = text; refresh(); }
    private void toggle() {
        showDetail(null);
        Intent service = new Intent(this,JingVpnService.class);
        if (JingVpnService.connected) { startService(service.setAction(JingVpnService.STOP)); return; }
        if (JingVpnService.busy || importing) return;
        Intent consent = VpnService.prepare(this);
        if (consent != null) startActivityForResult(consent, CONSENT); else begin();
    }
    private void begin() { startForegroundService(new Intent(this,JingVpnService.class).setAction(JingVpnService.START)); }
    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code,result,data);
        if (code == CONSENT) {
            if (result == RESULT_OK) begin(); else showDetail("已取消授权，VPN 没有启动");
        }
        if (code == IMPORT && result == RESULT_OK && data != null && data.getData() != null) {
            importing = true; refresh();
            io.execute(() -> {
                String resultText;
                File tmp = new File(getFilesDir(),"profile.new");
                try (InputStream dataIn = getContentResolver().openInputStream(data.getData())) {
                    if (dataIn == null) throw new IOException();
                    try(FileOutputStream out = new FileOutputStream(tmp)) {
                        byte[] b=new byte[8192]; int n, total=0;
                        while((n=dataIn.read(b))!=-1) {
                            total += n; if (total >1048576) throw new IOException();
                            out.write(b,0,n);
                        }
                        if(total==0) throw new IOException();
                        out.getFD().sync();
                    }
                    Files.move(tmp.toPath(),new File(getFilesDir(),"profile.yaml").toPath(), StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING);
                    resultText = "本地规则已导入；启动时校验";
                } catch (Exception e) { tmp.delete(); resultText = "导入失败，请选择不超过 1 MB 的本地 YAML"; }
                final String done = resultText;
                ui.post(() -> { importing = false; showDetail(done); });
            });
        }
    }
    private final Runnable watch = new Runnable() { public void run() { refresh(); ui.postDelayed(this,250); }};
    @Override protected void onResume() { super.onResume(); ui.post(watch); }
    @Override protected void onPause() { ui.removeCallbacks(watch); super.onPause(); }
    @Override protected void onDestroy() { io.shutdown(); super.onDestroy(); }
    private String rendered;
    private void refresh() {
        if (state==null) return;
        boolean hasProfile = new File(getFilesDir(),"profile.yaml").exists();
        String snapshot = JingVpnService.state + "|" + JingVpnService.connected + "|" + JingVpnService.busy + "|" + importing + "|" + hasProfile + "|" + feedback;
        if (snapshot.equals(rendered)) return;
        rendered = snapshot;
        state.setText(JingVpnService.state);
        primary.setText(JingVpnService.connected ? "停止 VPN" : "启动 VPN");
        primary.setEnabled(!JingVpnService.busy && !importing);
        primary.setAlpha(primary.isEnabled()?1f:.55f);
        choose.setEnabled(!JingVpnService.busy && !JingVpnService.connected && !importing);
        choose.setAlpha(choose.isEnabled()?1f:.55f);
        reset.setVisibility(hasProfile ? View.VISIBLE : View.GONE);
        reset.setEnabled(choose.isEnabled());
        reset.setAlpha(reset.isEnabled()?1f:.55f);
        profile.setText(hasProfile ? "自定义规则  ·  保存在此设备" : "内置直连  ·  由 Mihomo 处理");
        detail.setText(feedback != null ? feedback : JingVpnService.connected ? "Android 流量已接入 Mihomo，出口由当前规则决定。" : "启动前会由 Android 请求 VPN 权限。");
    }
}
