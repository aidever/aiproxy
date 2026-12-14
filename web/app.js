"use strict";
const el = id => document.getElementById(id);
let state, draft, busy = false;

function note(text = "", error = false) {
  el("feedback").textContent = text;
  el("feedback").classList.toggle("error", error);
}

function refreshControls() {
  el("generate").disabled = busy || !state || state.blocked;
  el("undo").disabled = busy || !state?.can_undo || state.blocked;
  el("apply").disabled = busy || !draft || !state || state.blocked;
  el("cancel").disabled = busy;
}

async function send(path, body) {
  const response = await fetch("/api/" + path, body ? {
    method: "POST", headers: {"Content-Type": "application/json"}, body: JSON.stringify(body)
  } : {cache: "no-store"});
  const data = await response.json().catch(() => null);
  if (!response.ok || !data) throw new Error(data?.error || "无法读取本机服务，请重试。");
  return data;
}

function update(next) {
  state = next;
  el("connection").textContent = next.blocked ? "内核待恢复" : "本机服务已连接";
  el("dot").classList.toggle("ok", !next.blocked);
  el("revision").textContent = "当前版本 · " + next.revision;
  el("mode").textContent = next.model ? "模型辅助 · 只生成提案" : "离线模式 · 使用固定句式";
  el("available").textContent = "可用出口：" + next.policies.join("、");
  refreshControls();
}

function showPreview(value) {
  draft = value;
  el("preview").hidden = !value;
  el("diff").replaceChildren();
  if (value) {
    el("preview-title").textContent = value.before ? "替换一条规则" : "添加一条规则";
    const range = value.intent.kind === "domain_suffix" ? "及其子域名" : "（不含子域名）";
    el("meaning").textContent = value.intent.domain + range + "将走 " + value.intent.target + "。";
    for (const [label, rule, css] of [["原规则", value.before, "old"], ["新规则", value.after, "new"]]) {
      if (!rule) continue;
      const line = document.createElement("div"), code = document.createElement("code");
      line.className = css;
      code.textContent = label + " · " + rule;
      line.append(code);
      el("diff").append(line);
    }
    el("preview-title").tabIndex = -1;
    el("preview-title").focus();
  }
  refreshControls();
}

async function perform(message, action) {
  if (busy) return;
  busy = true;
  refreshControls();
  note(message);
  try { await action(); }
  catch (error) {
    note(error.message, true);
    try { update(await send("status")); }
    catch {
      state = undefined;
      el("connection").textContent = "本机服务未连接";
      el("dot").classList.remove("ok");
    }
    if (draft && state?.revision !== draft.base) showPreview(null);
  }
  finally { busy = false; refreshControls(); }
}

el("example").onclick = () => {
  el("question").value = "让 example.com 走 DIRECT";
  el("question").focus();
};
el("prompt").onsubmit = event => {
  event.preventDefault();
  const text = el("question").value.trim();
  if (!text) return;
  perform("正在检查现有规则…", async () => {
    showPreview(null);
    showPreview(await send("preview", {text}));
    note("已通过配置校验。未改动当前配置。");
  });
};
el("cancel").onclick = () => { showPreview(null); note("已丢弃预览。"); el("question").focus(); };
el("apply").onclick = () => {
  if (!draft) return;
  perform("正在应用并保存…", async () => {
    const next = await send("apply", {id: draft.id, base: draft.base});
    update(next); showPreview(null); note("已应用本机规则。新连接将使用新规则。"); el("question").focus();
  });
};
el("undo").onclick = () => perform("正在撤销上次应用…", async () => {
  const next = await send("undo", {base: state.revision});
  update(next); showPreview(null); note("已回到上次应用前的规则。"); el("question").focus();
});
perform("", async () => update(await send("status")));
