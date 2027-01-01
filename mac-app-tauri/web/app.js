import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createIcons, icons } from "lucide";

const $ = (id) => document.getElementById(id);
const tauriReady = Boolean(window.__TAURI_INTERNALS__);

const statusText = {
  idle: "未连接",
  stopped: "未连接",
  connecting: "连接中",
  registered: "等待手机",
  bridged: "已桥接",
  reconnecting: "重连中",
  fatal: "连接失败",
};

const statusDetail = {
  idle: "等待连接",
  stopped: "等待连接",
  connecting: "正在连接中继服务",
  registered: "等待手机连接",
  bridged: "手机已连接",
  reconnecting: "网络暂时不可用",
  fatal: "请检查连接设置",
};

const fallbackState = {
  status: "stopped",
  detail: "等待连接",
  fatal_code: "",
  server: "",
  personal: true,
  remote_allowed: false,
  name: "",
  revision: -1,
  capabilities: { dictation_modes: [] },
  audio_device: "",
  password_set: false,
  auto_reconnect: true,
  talking: false,
  dictation_enabled: false,
  dictation_mode: "hold",
  fn_accessibility_granted: true,
  fn_held: false,
  peer_name: "",
  audio: { state: "idle", peak: 0 },
  audio_frames: 0,
  audio_bytes: 0,
  dropped_audio_frames: 0,
  audio_error: "",
  events: [],
};

let state = fallbackState;
let renderStarted = false;
let toastTimer = null;
let catalog = { catalog_revision: 0, routes: [] };
let applyingRoute = false;
let editingSettings = false;
// 连接按钮图标/文案只随「已连接与否」变化；桥接期间 app-state 约 2Hz 到达，
// 状态未变时跳过重建与全文档 SVG 图标重建，避免无谓的前端开销（PLAN-020）
let lastConnectIconState = null;
// 高频 app-state（音频统计等）只更新文本；列表/下拉/告警只在相关字段变化时重建
// （PLAN-021：音频输出失败时曾出现按帧重复推送，前端不应每事件重建 DOM）
let lastEventsSignature = null;

let lastAudioAlertText = null;
let lastMeterHtml = null;
// 「显示密码」是显式动作：显示后保持，直到状态/密码变化或再次点按
let passwordRevealed = false;
let cachedPassword = "";
let pairingGeneration = 0;

function formatBytes(value) {
  if (!Number.isFinite(value) || value < 1024) return `${Math.max(0, value || 0)} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

function formatEventTime(timestamp) {
  const date = new Date(Number(timestamp || 0) * 1000);
  if (Number.isNaN(date.getTime()) || !timestamp) return "--:--";
  return date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}

function statusIsConnected(value) {
  return ["connecting", "registered", "bridged", "reconnecting"].includes(value);
}

function displayStatus(value) {
  return statusText[value] || "未连接";
}

function showToast(message, tone = "normal") {
  const toast = $("toast");
  toast.textContent = message;
  toast.dataset.tone = tone;
  toast.classList.add("is-visible");
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => toast.classList.remove("is-visible"), 3200);
}

function renderIcons() {
  createIcons({ icons, attrs: { "stroke-width": 1.8 } });
}

function commandError(error) {
  if (error && typeof error === "object") {
    return error.message || `${error.code || "command-error"}`;
  }
  try {
    const parsed = JSON.parse(error);
    return parsed.message || "操作失败";
  } catch {
    return String(error || "操作失败");
  }
}

async function call(command, args = {}) {
  if (!tauriReady) {
    throw { code: "desktop-only", message: "请在 Remote Voice 桌面应用中运行" };
  }
  return invoke(command, args);
}

function setText(element, value) {
  const text = value === null || value === undefined ? "" : String(value);
  if (element.textContent !== text) element.textContent = text;
}

function selectedRoute() {
  return catalog.routes.find((route) => route.id === $("audio-device").value);
}

function updateRouteButton() {
  const route = selectedRoute();
  setText($("apply-audio"),route?.kind==="managed" ? "创建并自动启用" : "使用此设备");
  $("disable-mic").hidden = !catalog.routes.some((r) => r.current && r.kind==="managed");
  $("apply-audio").disabled = applyingRoute || !route?.available || route.current;
}

function renderAudioOptions() {
  const select = $("audio-device");
  const current = catalog.routes.find((r) => r.current);
  select.replaceChildren();
  if (!current) {
    const hint = catalog.routes.length ? "请选择写入设备" : "暂无可用设备";
    select.add(new Option(hint, ""));
  }
  for (const route of catalog.routes) {
    const label = route.kind === "recommended" ? route.label + "（推荐）" : route.label;
    const option = new Option(label, route.id);
    option.disabled = !route.available;
    select.add(option);
  }
  select.value = current?.id || "";
  updateRouteButton();
  renderRouteStatus();
}

function renderRouteStatus() {
  const audio = state.audio;
  const current = catalog.routes.find((r) => r.current);
  const input = audio.input_label || current?.input_label;
  const output = audio.output_label || current?.label;
  const guidance = input ? "会议软件请选择 " + input : "请在目标应用确认输入";
  setText($("audio-input"), output ? "写入 " + output + " · " + guidance : state.capabilities.managed_microphone ? "选择 Remote Voice Mic 后创建本机虚拟麦克风" : "选择设备后点击“使用此设备”");
  $("retry-audio").hidden = !["blocked", "retrying"].includes(audio.state);
}

async function applyRoute() {
  const route = selectedRoute();
  if (!route?.available || applyingRoute || route.current) return;
  const warning = route.needs_confirmation ? "该设备可能直接外放手机声音。" : "";
  const message = route.kind==="managed" ?
    "在当前用户的音频服务中创建 Remote Voice Mic，并在以后启动时自动创建？退出时会移除本应用创建的设备，不会代为允许远程语音。" : warning + "更换设备会中断本次输出，之后的声音将转到“" + route.label + "”。确认使用？";
  if (!window.confirm(message)) return;
  applyingRoute = true;
  updateRouteButton();
  try {
    // 音频独立提交。后端也按 audio_only 保留自己的最新连接与听写设置。
    const next = await call("save_settings", {
      server: state.server, name: state.name, audioDevice: state.audio_device,
      dictationEnabled: state.dictation_enabled, dictationMode: state.dictation_mode,
      autoReconnect: state.auto_reconnect,
      audioSelection: {
        kind: route.kind, id: route.id, catalog_revision: catalog.catalog_revision,
        confirmed: true, audio_only: true,
      },
    });
    render(next);
    await refreshAudioDevices(true);
    showToast("已保存写入设备");
  } catch (error) {
    if (error?.code === "catalog_changed") await refreshAudioDevices(true);
    showToast(commandError(error), "error");
  } finally {
    applyingRoute = false;
    updateRouteButton();
  }
}

function renderEvents() {
  const events = Array.isArray(state.events) ? state.events : [];
  const signature = JSON.stringify(events.slice(0, 50));
  if (signature === lastEventsSignature) return;
  lastEventsSignature = signature;
  const list = $("event-list");
  list.replaceChildren();
  events.slice(0, 50).forEach((event) => {
    const item = document.createElement("li");
    item.className = "event-item";
    item.dataset.level = event.level || "info";

    const marker = document.createElement("span");
    marker.className = "event-marker";
    marker.setAttribute("aria-hidden", "true");
    const message = document.createElement("span");
    message.className = "event-message";
    message.textContent = event.message || "";
    const time = document.createElement("time");
    time.textContent = formatEventTime(event.at);
    time.dateTime = event.at ? new Date(event.at * 1000).toISOString() : "";
    item.append(marker, message, time);
    list.append(item);
  });
  $("empty-events").hidden = events.length > 0;
}

function renderConnectButton() {
  const button = $("connect-toggle");
  const connected = state.personal ? state.remote_allowed : statusIsConnected(state.status);
  const title = state.personal
    ? (connected ? "关闭远程语音" : "允许远程语音")
    : (connected ? "断开" : "连接");
  button.classList.toggle("is-disconnect", connected);
  button.setAttribute("aria-label", title);
  if (lastConnectIconState === title) return;
  lastConnectIconState = title;
  button.replaceChildren();
  const icon = document.createElement("i");
  icon.dataset.lucide = connected ? "power-off" : "power";
  icon.setAttribute("aria-hidden", "true");
  const label = document.createElement("span");
  label.textContent = title;
  button.append(icon, label);
  renderIcons();
}

function renderRelayLine(status) {
  const connected = statusIsConnected(status);
  const lineState = connected
    ? (status === "connecting" || status === "reconnecting" ? "progress" : "true")
    : status === "fatal" ? "fatal" : "false";
  const line = $("relay-line");
  if (line.dataset.connected !== lineState) line.dataset.connected = lineState;
  setText($("relay-summary"), state.server || "未配置服务器");
  setText(
    $("relay-detail"),
    !state.server
      ? "点击填写服务器地址"
      : status === "fatal"
        ? "连接失败 · 点击本卡检查设置"
        : connected
          ? "保存修改将自动换线重连"
          : "点「连接」开始 · 点击本卡修改",
  );
}

function supportsFn() {
  return Boolean(state.capabilities?.dictation_modes?.length);
}

function renderCapabilities() {
  $("dictation-fields").hidden = !supportsFn();
  const warnings = [];
  if (state.capabilities?.tray === "unavailable") warnings.push("菜单栏不可用，关闭窗口将退出");
  if (state.capabilities?.keep_awake === "unavailable") warnings.push("无法阻止空闲休眠，连接可能中断");
  const alert = $("platform-alert");
  alert.hidden = !warnings.length;
  setText(alert, warnings.join("。"));
}

/** 区分本机输出、手机按住和已收到音频。 */
function renderAudioMeter(status) {
  const meter = $("meter");
  const live = status === "bridged" && state.audio.state === "ready";
  const fnHeld = supportsFn() && state.fn_held;
  $("fn-accessibility-hint").hidden = !supportsFn() || !state.dictation_enabled || state.fn_accessibility_granted;
  const peak = live ? Math.min(1, Math.max(0, state.audio.peak / 32768)) : 0;
  meter.style.setProperty("--peak", String(Math.sqrt(peak)));
  let meterHtml;
  if (state.audio_error) {
    meterHtml = state.audio.state === "retrying" ? "设备异常，正在重试" : "请检查写入设备";
  } else if (state.audio.state === "preparing") {
    meterHtml = "正在准备音频输出";
  } else if (live && state.talking) {
    const drops = Number(state.audio.dropped_frames || 0).toLocaleString("zh-CN");
    const activity = state.audio.recent_pcm ? "正在接收音频" : "手机已按住，等待音频";
    meterHtml = activity + (fnHeld ? " · <b>模拟 Fn</b>" : "") + " · 丢弃 " + drops + " 帧";
  } else if (live) {
    meterHtml = "音频可用 · 按住手机按钮开始说话";
  } else if (status === "bridged") {
    meterHtml = "手机已连接，等待音频设备";
  } else if (statusIsConnected(status)) {
    meterHtml = "等待手机上线";
  } else {
    meterHtml = "未连接";
  }
  if (meterHtml !== lastMeterHtml) {
    lastMeterHtml = meterHtml;
    $("audiost").innerHTML = meterHtml;
  }
  // 手动解除兜底：模拟 Fn 期间可见（断线悬空时点按或按一次物理 Fn 均可放下）
  $("release-fn").hidden = !fnHeld;
}

function render(next) {
  // 首次拉取和命令返回可能落后于事件。相同版本支持本地显隐切换。
  if ((next.revision ?? -1) < state.revision) return;
  const previousStatus = state.status;
  state = { ...fallbackState, ...next };
  const status = state.status || "stopped";
  const cluster = $("status-cluster");
  if (cluster.dataset.status !== status) cluster.dataset.status = status;
  setText($("status-label"), displayStatus(status));
  // 证书更换恢复弹层：只在 fatal 且后端标记 cert-changed 时出现（PLAN-025）
  const certChanged = status === "fatal" && state.fatal_code === "cert-changed";
  if ($("cert-overlay").hidden !== !certChanged) $("cert-overlay").hidden = !certChanged;
  setText($("server-summary"), state.server || "尚未配置服务器");
  setText($("connection-detail"), state.detail || statusDetail[status] || "等待连接");
  setText(
    $("peer-summary"),
    state.peer_name
      ? `${state.peer_name} 已连接`
      : status === "bridged" ? "手机已连接" : "手机未连接",
  );
  // 配对动作可用性：需要已设置的服务器密码 + 可解析的服务器地址
  const personal = state.personal;
  $("connect-toggle").hidden = personal;
  if (personal && status === "bridged" && previousStatus !== "bridged") {
    localStorage.setItem("hasPairedPhone", "1");
  }
  const enabled = personal && state.remote_allowed;
  const pairingReady = personal ? enabled : Boolean(state.password_set && pairingServerPart());
  $("legacy-secret").hidden = personal;
  $("btn-show-password").hidden = personal;
  $("btn-copy-password").hidden = personal;
  $("allow-voice").hidden = !personal;
  setText($("allow-voice"), enabled ? "关闭远程语音" : "允许远程语音");
  if (enabled && !statusIsConnected(status)) setText($("connection-detail"), "点右上角重连");
  $("btn-qr").hidden = personal && !enabled;
  $("reset-pairing").hidden = !personal;
  $("clear-trust").hidden = personal;
  setText($("signal-title"), personal ? "远程语音" : "配对");
  if (personal) {
    setText($("server-summary"), enabled ? "首次扫码配对，以后自动连接" : "允许后，已配对手机可向本机传音");
    if (!enabled) setText($("connection-detail"), "已关闭 · 首次允许后用手机扫码");
    if (!enabled || (status === "bridged" && previousStatus !== "bridged")) closePairingQr();
  }
  $("btn-qr").disabled = !pairingReady;
  $("btn-qr").title = pairingReady
    ? "出示配对二维码（手机扫码一键添加）"
    : state.password_set
      ? "先在连接设置里填写服务器地址"
      : "先在连接设置里设置服务器密码";
  $("btn-copy-password").disabled = !state.password_set;
  $("btn-show-password").disabled = !state.password_set;
  // 密码展示：默认掩码；显式「显示密码」后展示明文（缓存的配对载荷里解析）
  const code = $("password-code");
  const shown = state.password_set
    ? (passwordRevealed && cachedPassword ? cachedPassword : "••••-••••")
    : "未设置";
  setText(code, shown);
  setText($("device-status"), state.name ? `设备：${state.name}` : personal ? "个人配对 · Remote Voice 0.4.1" : "身份：首次连接自动建立");
  renderCounters();

  // 弹窗打开期间不回填连接设置，避免高频 app-state 事件冲掉用户未提交的编辑
  if (!editingSettings) fillConnectionSettings();
  renderRelayLine(status);
  if (personal) setText($("relay-detail"), "默认中继 · 无需手动配置");
  renderCapabilities();
  renderAudioMeter(status);
  renderRouteStatus();
  renderAudioAlert();
  renderEvents();
  renderConnectButton();
  renderStarted = true;
}

/** 音频统计是最高频字段，只走轻量文本更新 */
function renderCounters() {
  setText($("audio-frames"), Number(state.audio.received_frames ?? state.audio_frames ?? 0).toLocaleString("zh-CN"));
  setText($("audio-bytes"), formatBytes(Number(state.audio_bytes || 0)));
  setText($("dropped-frames"), Number(state.audio.dropped_frames ?? state.dropped_audio_frames ?? 0).toLocaleString("zh-CN"));
}

function renderAudioAlert() {
  const text = state.audio_error || "";
  if (text === lastAudioAlertText) return;
  lastAudioAlertText = text;
  const alert = $("audio-alert");
  alert.hidden = !text;
  alert.textContent = text;
}

async function refreshAudioDevices(quiet = false) {
  try {
    const next = await call("list_audio_routes");
    if (next.catalog_revision < catalog.catalog_revision) return;
    catalog = next;
    renderAudioOptions();
    if (!quiet) showToast(`已发现 ${catalog.routes.length} 个输出设备`);
  } catch (error) {
    showToast(commandError(error), "error");
  }
}

async function runAction(action, successMessage = "已完成") {
  try {
    const next = await action();
    if (next) render(next);
    if (successMessage) showToast(successMessage);
    return next;
  } catch (error) {
    showToast(commandError(error), "error");
    return null;
  }
}

// ---- 配对（服务器密码 + 二维码）----

/** 归一化配置里的服务器地址为 authority 部分（host[:port]）；不可解析返回空串。 */
function pairingServerPart() {
  const server = (state.server || "").trim();
  let s = server.replace(/^(?:https|rvs?):\/\//i, "");
  if (/^https:\/\//i.test(server)) s = s.replace(/\/$/, "");
  s = s.split("?")[0].trim();
  // 与后端 parse_server 同规则的轻量校验：非空、无空白、无斜杠
  if (!s || /\s/.test(s) || s.includes("/")) return "";
  return s;
}

/** 仅在配对弹窗中从 d 取设备尾号，不能把密码或整段载荷当作编号。 */
function parsePairingPayload(payload) {
  const query = payload.split("?")[1] || "";
  const params = new URLSearchParams(query.replace(/\+/g, "%20"));
  return { password: params.get("s") || "", deviceId: params.get("d") || "" };
}

async function fetchPairingPayload() {
  const generation = pairingGeneration;
  const server = state.server;
  const payload = await call("get_pairing_payload");
  if (generation !== pairingGeneration || server !== state.server) {
    throw { message: "配对页面已关闭，请重新打开" };
  }
  cachedPassword = state.personal ? "" : parsePairingPayload(payload).password;
  return payload;
}

/** 用 vendor/qrcode.js 生成模块矩阵（版本自动：从 v1 起尝试），渲染为 SVG。 */
function renderPairingQr(uri) {
  // 中文设备名需要 UTF-8 字节模式（库默认单字节编码会出错）
  window.qrcode.stringToBytes = window.qrcode.stringToBytesFuncs["UTF-8"];
  const qr = window.qrcode(0, "M");
  try {
    qr.addData(uri, "Byte");
    qr.make();
  } catch {
    return null;
  }
  const count = qr.getModuleCount();
  // 每格使用整数像素，四边各留至少 4 格白边，避免取整后定位图案失真。
  const size = count * Math.floor(300 / (count + 8));
  const cells = [];
  for (let y = 0; y < count; y++) {
    for (let x = 0; x < count; x++) {
      if (qr.isDark(y, x)) {
        cells.push(`<rect x="${x}" y="${y}" width="1" height="1"/>`);
      }
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${count} ${count}" ` +
    `shape-rendering="crispEdges"><rect width="${count}" height="${count}" fill="#fff"/>` +
    `<g fill="#111">${cells.join("")}</g></svg>`;
}

async function showPairingQr() {
  let payload;
  try {
    payload = await fetchPairingPayload();
  } catch (error) {
    showToast(commandError(error), "error");
    return;
  }
  if (state.personal && !state.remote_allowed) return;
  const { deviceId } = parsePairingPayload(payload);
  const hint = state.personal
    ? "用手机「扫码配对」。持码者可向本机传音，请勿分享截图。"
    : "用手机「扫码配对」。二维码含服务器地址与密码，请勿分享截图。";
  setText($("qr-hint"), deviceId ? `本机编号末尾 ${deviceId.slice(-12)}。${hint}` : hint);
  const svg = renderPairingQr(payload);
  if (!svg) {
    showToast("二维码生成失败", "error");
    return;
  }
  $("qr-box").innerHTML = svg;
  setText($("qr-secret"), cachedPassword);
  $("qr-overlay").hidden = false;
}

function closePairingQr() {
  pairingGeneration += 1;
  $("qr-overlay").hidden = true;
  $("qr-box").innerHTML = "";
  setText($("qr-hint"), "");
  setText($("qr-secret"), "");
  if (!passwordRevealed) cachedPassword = "";
}

async function togglePasswordVisibility() {
  if (!state.password_set) return;
  if (passwordRevealed && cachedPassword) {
    passwordRevealed = false;
    render(state);
    return;
  }
  try {
    await fetchPairingPayload();
    passwordRevealed = true;
    render(state);
  } catch (error) {
    showToast(commandError(error), "error");
  }
}

async function copyPassword() {
  if (!state.password_set) return;
  let password = cachedPassword;
  try {
    if (!password) {
      await fetchPairingPayload();
      password = cachedPassword;
    }
    await navigator.clipboard.writeText(password);
    showToast("服务器密码已复制");
  } catch (error) {
    if (typeof error === "object" && error && error.code) {
      showToast(commandError(error), "error");
      return;
    }
    // 剪贴板不可用时退化为临时 textarea
    const input = document.createElement("textarea");
    input.value = password || "";
    input.style.position = "fixed";
    input.style.opacity = "0";
    document.body.append(input);
    input.select();
    document.execCommand("copy");
    input.remove();
    showToast("服务器密码已复制");
  }
}

async function toggleConnection() {
  if (editingSettings) return;
  if (state.personal) {
    if (state.remote_allowed) {
      await runAction(() => call("disconnect"), "已关闭远程语音");
    } else {
      await allowVoice();
    }
    return;
  }
  if (statusIsConnected(state.status)) {
    await runAction(() => call("disconnect"), "已断开连接");
    return;
  }
  if (!$("server").value.trim()) {
    openSettings();
    showToast("请先填写服务器地址", "error");
    return;
  }
  await runAction(async () => {
    // 连接动作同时提交当前设置，让首次使用只需在弹窗填一次服务器地址即可开始。
    await call("save_settings", readSettings());
    return call("connect");
  }, "正在连接");
}

async function allowVoice() {
  const first = !state.remote_allowed;
  const next = await runAction(() => call("connect"), null);
  if (next && first && !localStorage.getItem("hasPairedPhone") && state.status !== "bridged") await showPairingQr();
}

function syncPasswordField() {
  const endpoint = $("server").value.trim().toLowerCase();
  const personal = /^https:\/\/voice-lz\.github\.ren(:443)?\/?$/.test(endpoint);
  $("server-password").closest("label").hidden = personal;
  if (personal) $("server-password").value = "";
}

function readSettings() {
  return {
    server: $("server").value.trim(),
    name: $("device-name").value.trim(),
    audioDevice: state.audio_device,
    dictationEnabled: supportsFn() ? $("dictation-enabled").checked : state.dictation_enabled,
    dictationMode: supportsFn() ? $("dictation-mode").value : state.dictation_mode,
    autoReconnect: $("auto-reconnect").checked,
  };
}

function fillConnectionSettings() {
  $("server").value = state.server || "";
  $("device-name").value = state.name || "";
  $("auto-reconnect").checked = state.auto_reconnect !== false;
  $("dictation-enabled").checked = state.dictation_enabled !== false;
  $("dictation-mode").value = state.dictation_mode || "hold";
}

function openSettings() {
  editingSettings = true;
  fillConnectionSettings();
  $("server-password").value = "";
  setText(
    $("password-field-label"),
    state.password_set
      ? "服务器密码（留空保持不变）"
      : "服务器密码（至少 12 位；手机端输入它即可控制本机）",
  );
  $("settings-error").hidden = true;
  syncPasswordField();
  $("settings-overlay").hidden = false;
  $("server").focus();
}

function closeSettings() {
  editingSettings = false;
  $("settings-overlay").hidden = true;
  fillConnectionSettings();
}

async function saveSettings() {
  try {
    const next = await call("save_settings", readSettings());
    // 密码输入非空 = 更新服务器密码（走 Keychain + REGISTER 热更）
    const password = $("server-password").value.trim();
    if (password && !next.personal) {
      await call("set_server_password", { password });
    }
    render(next);
    closeSettings();
    showToast("设置已保存");
  } catch (error) {
    const box = $("settings-error");
    box.textContent = commandError(error);
    box.hidden = false;
  }
}

function bindEvents() {
  $("server").addEventListener("input", syncPasswordField);
  $("allow-voice").addEventListener("click", toggleConnection);
  $("reset-pairing").addEventListener("click", async () => {
    if (!window.confirm("断开全部手机并使旧二维码失效？再次允许后，需要重新扫码。")) return;
    const next = await runAction(() => call("reset_pairing"), "配对已重置");
    if (next) {
      localStorage.removeItem("hasPairedPhone");
      closeSettings();
    }
  });
  $("btn-show-password").addEventListener("click", togglePasswordVisibility);
  $("btn-copy-password").addEventListener("click", copyPassword);
  $("btn-qr").addEventListener("click", showPairingQr);
  $("close-qr").addEventListener("click", closePairingQr);
  $("qr-overlay").addEventListener("click", (event) => {
    if (event.target === $("qr-overlay")) closePairingQr();
  });
  $("connect-toggle").addEventListener("click", toggleConnection);
  // 右上状态胶囊点按 = 连接/断开/重试（V3.2 原型交互，与底部按钮同语义）
  $("status-cluster").addEventListener("click", () => {
    if (!state.personal) return toggleConnection();
    if (state.remote_allowed && !statusIsConnected(state.status)) allowVoice();
  });
  $("relay-panel").addEventListener("click", openSettings);
  $("open-settings").addEventListener("click", openSettings);
  $("close-settings").addEventListener("click", closeSettings);
  $("cancel-settings").addEventListener("click", closeSettings);
  $("settings-overlay").addEventListener("click", (event) => {
    if (event.target === $("settings-overlay")) closeSettings();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !$("settings-overlay").hidden) closeSettings();
  });
  $("save-settings").addEventListener("click", saveSettings);
  $("release-fn").addEventListener("click", () =>
    runAction(() => call("release_fn"), "已放下 Fn"));
  $("request-fn-accessibility").addEventListener("click", () =>
    runAction(() => call("request_fn_accessibility"), null));
  $("open-fn-accessibility").addEventListener("click", () =>
    runAction(() => call("open_fn_accessibility"), null));
  $("clear-trust").addEventListener("click", () => {
    if (!window.confirm("清除当前服务器信任后，下一次连接会重新接受服务器证书。继续吗？")) {
      return;
    }
    runAction(
      () => call("clear_server_trust"),
      "服务器信任已清除，下次连接将重新建立",
    );
  });
  // 证书更换恢复弹层：重新信任 = 清 pin 后显式连接——fatal 不属于后端 active
  // 状态，clear_server_trust 不会自动重连；「暂不连接」必须走 disconnect 让状态
  // 离开 fatal（只隐藏弹层会被下一次 render 按 fatal+cert-changed 盖回）
  $("cert-retrust").addEventListener("click", () =>
    runAction(async () => {
      await call("clear_server_trust");
      return call("connect");
    }, "已重新信任服务器，正在连接"));
  $("cert-dismiss").addEventListener("click", () =>
    runAction(() => call("disconnect"), null));
  $("audio-device").addEventListener("change", updateRouteButton);
  $("apply-audio").addEventListener("click", applyRoute);
  $("disable-mic").addEventListener("click", async () => {
    if (!window.confirm("移除 Remote Voice Mic 并停止自动创建？使用它的会议软件可能切回默认麦克风。")) return;
    if (await runAction(() => call("disable_microphone"), "已关闭自动创建")) await refreshAudioDevices(true);
  });
  $("retry-audio").addEventListener("click", () => runAction(() => call("retry_audio"), null));
  $("refresh-audio").addEventListener("click", () => refreshAudioDevices(false));
  $("clear-history").addEventListener("click", () =>
    runAction(() => call("clear_history"), "事件已清空"));
}

async function boot() {
  bindEvents();
  render(fallbackState);
  renderIcons();
  if (!tauriReady) {
    showToast("预览模式：请通过桌面应用连接", "normal");
    return;
  }
  try {
    await listen("receiver-hidden", () => {
      closePairingQr();
      passwordRevealed = false;
      cachedPassword = "";
      $("server-password").value = "";
      render(state);
    });
    await listen("app-state", (event) => render(event.payload));
    const current = await call("get_state");
    render(current);
    await refreshAudioDevices(true);
  } catch (error) {
    showToast(commandError(error), "error");
  }
}

boot();
