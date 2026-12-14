// SPDX-License-Identifier: GPL-3.0-only
package cn.jingproxy.remote;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import org.json.JSONObject;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import javax.net.ssl.SSLException;

public final class MainActivity extends Activity {
    private static final int BG = Color.rgb(16,30,32), CARD = Color.rgb(25,44,46),
            FIELD = Color.rgb(13,27,29), INK = Color.rgb(231,242,238),
            MUTED = Color.rgb(158,187,181), MINT = Color.rgb(167,219,208),
            WARN = Color.rgb(247,201,148);
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private RemoteClient client;
    private boolean loading, canUndo, serverBlocked;
    private long revision = -1;
    private JSONObject pending;
    private EditText url, token, cert, text;
    private TextView status, delta, before, after, hint;
    private LinearLayout root, setup, workspace, previewBox;
    private Button connect, refresh, preview, apply, undo, disconnect;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(BG);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setClipToPadding(false);
        scroll.setBackgroundColor(BG);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(22), dp(22), dp(22), dp(26));
        scroll.addView(root, new ScrollView.LayoutParams(-1, -2));
        setContentView(scroll);

        TextView eyebrow = label("径  /  PRIVATE WORKBENCH", 11, MINT, true);
        eyebrow.setLetterSpacing(.18f);
        add(root, eyebrow, 0);
        add(root, label("远程工作台", 34, INK, true), 7);
        add(root, label("Android 测试版 · 不接管手机流量", 14, WARN, true), 7);
        add(root, label("规则只应用到你连接的径服务。手机的 VPN、系统代理和 DNS 保持不变。", 14, MUTED, false), 8);

        setup = block();
        add(root, setup, 22);
        add(setup, label("连接受信设备", 20, INK, true), 0);
        add(setup, label("在运行径的电脑上启动 HTTPS 管理网关。复制它显示的地址与令牌。", 13, MUTED, false), 7);
        add(setup, label("HTTPS 管理地址", 13, MINT, true), 16);
        url = input("https://192.168.1.10:18781", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI, false);
        add(setup, url, 5);
        add(setup, label("访问令牌", 13, MINT, true), 12);
        token = input("64 位令牌", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD, false);
        add(setup, token, 5);
        add(setup, label("证书 SHA-256 · 仅自签测试需要", 13, MINT, true), 12);
        cert = input("可选 · 从电脑终端核对取得", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, false);
        add(setup, cert, 5);
        connect = button("连接远程工作台", true);
        add(setup, connect, 15);
        connect.setOnClickListener(v -> connect());

        status = label("", 14, MINT, false);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        add(root, status, 16);

        workspace = block();
        add(root, workspace, 15);
        workspace.setVisibility(View.GONE);
        add(workspace, label("规则指令", 20, INK, true), 0);
        hint = label("", 13, MUTED, false);
        add(workspace, hint, 6);
        text = input("例如：让 example.com 走 REJECT", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE, true);
        add(workspace, text, 14);
        preview = button("生成预览", true);
        preview.setOnClickListener(v -> preview());
        add(workspace, preview, 10);
        previewBox = block();
        previewBox.setBackground(shape(FIELD, 14, 0));
        add(workspace, previewBox, 12);
        previewBox.setVisibility(View.GONE);
        add(previewBox, label("待生效 · 尚未修改", 14, WARN, true), 0);
        delta = label("", 14, MUTED, false);
        add(previewBox, delta, 8);
        before = label("", 13, MUTED, false);
        before.setTypeface(Typeface.MONOSPACE);
        add(previewBox, before, 7);
        after = label("", 14, MINT, true);
        after.setTypeface(Typeface.MONOSPACE);
        add(previewBox, after, 8);
        apply = button("应用到远程设备", true);
        add(previewBox, apply, 12);
        apply.setOnClickListener(v -> confirmApply());

        LinearLayout line = new LinearLayout(this);
        line.setOrientation(LinearLayout.HORIZONTAL);
        refresh = button("刷新状态", false);
        undo = button("撤销上次", false);
        addWeighted(line, refresh, 0);
        addWeighted(line, undo, 6);
        add(workspace, line, 14);
        refresh.setOnClickListener(v -> update());
        undo.setOnClickListener(v -> confirmUndo());
        disconnect = button("结束远程连接", false);
        disconnect.setOnClickListener(v -> leave());
        add(workspace, disconnect, 8);
        text.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int a, int c, int f) {}
            @Override public void onTextChanged(CharSequence s, int a, int p, int c) {
                if (pending != null) clearPending();
                buttons();
            }
            @Override public void afterTextChanged(Editable s) {}
        });
        buttons();
    }

    private int dp(float value) { return (int) (value * getResources().getDisplayMetrics().density + .5f); }
    private GradientDrawable shape(int color, int corner, int stroke) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(color); d.setCornerRadius(dp(corner));
        if (stroke != 0) d.setStroke(dp(1), stroke);
        return d;
    }
    private TextView label(String value, int size, int color, boolean bold) {
        TextView v = new TextView(this);
        v.setText(value); v.setTextColor(color); v.setTextSize(size);
        v.setIncludeFontPadding(false);
        v.setLineSpacing(dp(3), 1);
        if (bold) v.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        return v;
    }
    private LinearLayout block() {
        LinearLayout v = new LinearLayout(this);
        v.setOrientation(LinearLayout.VERTICAL);
        v.setPadding(dp(16),dp(17),dp(16),dp(16));
        v.setBackground(shape(CARD, 18, Color.rgb(46,70,70)));
        return v;
    }
    private EditText input(String placeholder, int mode, boolean multiline) {
        EditText e = new EditText(this);
        e.setSingleLine(!multiline);
        e.setInputType(mode); e.setTextSize(15);
        e.setMinHeight(dp(multiline ? 82 : 47));
        e.setGravity(multiline ? Gravity.TOP | Gravity.START : Gravity.CENTER_VERTICAL | Gravity.START);
        e.setTextColor(INK); e.setHintTextColor(MUTED);
        e.setHint(placeholder); e.setContentDescription(placeholder);
        e.setPadding(dp(12),dp(11),dp(12),dp(11));
        e.setBackground(shape(FIELD, 12, Color.rgb(49,76,76)));
        e.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        return e;
    }
    private Button button(String cta, boolean strong) {
        Button b = new Button(this);
        b.setAllCaps(false); b.setText(cta); b.setTextSize(14);
        b.setTextColor(strong ? BG : MINT);
        b.setMinHeight(dp(48));
        b.setMinimumWidth(0);
        b.setPadding(dp(12),dp(10),dp(12),dp(10));
        int color = strong ? MINT : Color.rgb(31,58,60);
        b.setBackground(new android.graphics.drawable.RippleDrawable(
            ColorStateList.valueOf(strong ? Color.rgb(194,232,225) : Color.rgb(49,82,81)),
            shape(color, 12, 0), null));
        return b;
    }
    private void add(LinearLayout g, View v, int top) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(top); g.addView(v, lp);
    }
    private void addWeighted(LinearLayout g, View v, int left) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -2, 1f);
        lp.leftMargin = dp(left); g.addView(v, lp);
    }
    private void hideKeyboard() {
        View focused = getCurrentFocus();
        if (focused != null) {
            InputMethodManager manager = (InputMethodManager)getSystemService(Context.INPUT_METHOD_SERVICE);
            if (manager != null) manager.hideSoftInputFromWindow(focused.getWindowToken(), 0);
            focused.clearFocus();
        }
    }
    private void buttons() {
        connect.setEnabled(!loading);
        url.setEnabled(!loading); token.setEnabled(!loading); cert.setEnabled(!loading);
        boolean online = client != null && revision >= 0;
        preview.setEnabled(!loading && online && !serverBlocked && text.getText().length() > 0);
        refresh.setEnabled(!loading && online);
        disconnect.setEnabled(!loading);
        undo.setEnabled(!loading && online && !serverBlocked && canUndo);
        apply.setEnabled(!loading && online && !serverBlocked && pending != null);
        Button[] bs = {connect, preview, apply, refresh, undo, disconnect};
        for (Button b : bs) b.setAlpha(b.isEnabled() ? 1f : .47f);
    }
    private void say(String msg, boolean warn) {
        status.setTextColor(warn ? WARN : MINT);
        status.setText(msg);
    }
    private void connect() {
        if (loading) return;
        hideKeyboard();
        final RemoteClient target;
        final String pin = cert.getText().toString();
        try {
            target = new RemoteClient(url.getText().toString(), token.getText().toString(), pin);
        } catch (IllegalArgumentException ex) { say(ex.getMessage(), true); return; }
        catch (Exception ex) { say("地址或 TLS 配置无效，请检查后再试。", true); return; }
        if (!pin.trim().isEmpty()) {
            new AlertDialog.Builder(this)
                .setTitle("确认信任这张测试证书")
                .setMessage("请核对指纹来自 " + target.hostLabel() + " 上你亲自查看的终端。用指纹固定证书时，主机名仍须匹配。\n\n" + pin.trim())
                .setNegativeButton("取消", null)
                .setPositiveButton("指纹已核对", (dialog, which) -> connectTo(target))
                .show();
        } else connectTo(target);
    }
    private void connectTo(RemoteClient target) {
        if (loading) return;
        call(target, "status", null, "正在验证远程设备…", result -> {
            state(result);
            client = target;
            token.setText("");
            setup.setVisibility(View.GONE);
            workspace.setVisibility(View.VISIBLE);
            say("远程设备 · " + target.hostLabel() + "  |  版本 " + revision, false);
        });
    }
    private void leave() {
        client = null; revision = -1; canUndo = false; serverBlocked = false;
        clearPending(); text.setText("");
        workspace.setVisibility(View.GONE); setup.setVisibility(View.VISIBLE);
        say("远程连接已结束，远程规则未重置。", false);
        buttons();
    }
    private void state(JSONObject j) throws Exception {
        long version = j.getLong("revision");
        if (version < 0) throw new IllegalArgumentException("bad revision");
        revision = version;
        serverBlocked = j.optBoolean("blocked");
        canUndo = j.optBoolean("can_undo");
        if (pending != null && pending.optLong("base", -1) != revision) clearPending();
        hint.setText(serverBlocked ? "远端状态待恢复，不能提交改动。"
                : j.optBoolean("model") ? "远程 Responses 模型在线配置"
                : "离线模式：支持「让 example.com 走 DIRECT」及同类明确指令");
    }
    private void update() {
        if (client == null) return;
        call(client, "status", null, "正在读取远程版本…", result -> {
            clearPending(); state(result);
            say("远程设备 · " + client.hostLabel() + "  |  版本 " + revision, serverBlocked);
        });
    }
    private void clearPending() { pending = null; previewBox.setVisibility(View.GONE); }
    private void preview() {
        if (client == null || loading) return;
        hideKeyboard();
        final String ask = text.getText().toString().trim();
        if (ask.isEmpty() || ask.codePointCount(0, ask.length()) > 500) {
            say("请输入 1–500 字的规则指令。", true); return;
        }
        clearPending();
        JSONObject body = new JSONObject();
        try { body.put("text", ask); } catch (Exception ex) { return; }
        call(client, "preview", body, "远程服务正在核对规则…", result -> {
            if (!ask.equals(text.getText().toString().trim())) {
                say("指令已改变，请重新生成预览。", true); return;
            }
            result.getString("id"); result.getLong("base"); result.getString("after");
            pending = result;
            revision = result.getLong("base");
            String old = pending.isNull("before") ? "" : pending.optString("before", "");
            delta.setText(old.isEmpty() ? "新增规则 · 远端配置校验已通过" : "替换规则 · 远端配置校验已通过");
            before.setText("以前  " + (old.isEmpty() ? "没有相同规则" : old));
            after.setText("改为  " + pending.getString("after"));
            previewBox.setVisibility(View.VISIBLE);
            say("远程预览已准备好，尚未生效。", false);
            ScrollView wrapper = (ScrollView)root.getParent();
            if (wrapper != null) wrapper.post(() -> wrapper.smoothScrollTo(0,
                workspace.getTop() + previewBox.getTop() - dp(16)));
        });
    }
    private void confirmApply() {
        if (pending == null || client == null || loading) return;
        final JSONObject candidate = pending;
        new AlertDialog.Builder(this).setTitle("应用到远程设备？")
            .setMessage(client.hostLabel() + "\n\n" + candidate.optString("after")
                + "\n\n只改变远程代理的新连接。手机不受影响。")
            .setNegativeButton("再看看", null)
            .setPositiveButton("应用", (d,w) -> {
                if (pending != candidate || loading || client == null) return;
                JSONObject body = new JSONObject();
                try { body.put("id", candidate.getString("id")).put("base", candidate.getLong("base")); }
                catch (Exception ex) { return; }
                clearPending();
                call(client, "apply", body, "正在确认远程应用结果…", result -> {
                    state(result);
                    say("远程规则已生效 · 版本 " + revision, false);
                });
            }).show();
    }
    private void confirmUndo() {
        if (client == null || loading || !canUndo) return;
        final long base = revision;
        new AlertDialog.Builder(this).setTitle("撤销远程上次改动？")
            .setMessage("只影响 " + client.hostLabel() + " 上的径服务。")
            .setNegativeButton("取消", null)
            .setPositiveButton("撤销", (d,w) -> {
                if (base != revision || loading || client == null) return;
                JSONObject body = new JSONObject();
                try { body.put("base", base); } catch (Exception ex) { return; }
                clearPending();
                call(client, "undo", body, "正在确认远程撤销结果…", result -> {
                    state(result);
                    say("已撤销远程的上次改动 · 版本 " + revision, false);
                });
            }).show();
    }
    private interface Done { void handle(JSONObject response) throws Exception; }
    private void call(RemoteClient target, String action, JSONObject body, String message, Done done) {
        loading = true; say(message, false); buttons();
        io.execute(() -> {
            try {
                JSONObject reply = new JSONObject(target.request(action, body == null ? null : body.toString()));
                runOnUiThread(() -> {
                    if (isDestroyed() || isFinishing()) return;
                    loading = false;
                    try { done.handle(reply); }
                    catch (Exception ex) { failure(action, "远端响应无法确认，请刷新状态。"); }
                    buttons();
                });
            } catch (Exception ex) {
                String notice = "未能连接远程工作台。请确认地址、端口和私网连接。";
                if (ex instanceof RemoteClient.RequestError) {
                    RemoteClient.RequestError failure = (RemoteClient.RequestError)ex;
                    if (failure.status == 401) notice = "令牌无效或已轮换。请在设备上重新核对。";
                    else {
                        try {
                            String value = new JSONObject(failure.response).optString("error", "");
                            if (!value.isEmpty() && value.length() <= 280) notice = value;
                        } catch (Exception ignored) {}
                    }
                } else if (ex instanceof javax.net.ssl.SSLPeerUnverifiedException || ex instanceof SSLException) {
                    notice = "证书未验证。检查地址主机名、证书有效期及已核对的指纹。";
                }
                final String detail = notice;
                runOnUiThread(() -> {
                    if (!isDestroyed() && !isFinishing()) {
                        failure(action, detail);
                        buttons();
                    }
                });
            }
        });
    }
    private void failure(String action, String detail) {
        loading = false;
        if ("apply".equals(action) || "undo".equals(action)) {
            serverBlocked = true;
            detail += " 先刷新核对版本，不要重复提交。";
        }
        say(detail, true);
    }

    @Override protected void onDestroy() {
        io.shutdownNow();
        super.onDestroy();
    }
}
