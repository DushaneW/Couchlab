"use strict";
// Couchlab desktop UI. Device data is untrusted: everything is rendered with
// textContent via h(), never innerHTML.

const TOKEN_KEY = "couchlab-token";
const token = (() => {
  const m = location.hash.match(/token=([0-9a-f]+)/);
  if (m) {
    sessionStorage.setItem(TOKEN_KEY, m[1]);
    history.replaceState(null, "", location.pathname + "#connect");
    return m[1];
  }
  return sessionStorage.getItem(TOKEN_KEY);
})();

const $ = (sel) => document.querySelector(sel);

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    // Object form goes through CSSOM, which the page's CSP allows (inline style attributes are blocked).
    else if (k === "style") Object.assign(el.style, v);
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, String(v));
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

class ApiError extends Error {
  constructor(message, help) {
    super(message);
    this.help = help || null;
  }
}

async function api(path, { method = "GET", body, raw } = {}) {
  if (!token) throw new ApiError("This page needs the link printed by `couchlab ui`. Start Couchlab again and open that link.");
  const headers = { "X-Couchlab-Token": token };
  let payload = body;
  if (body !== undefined && !raw) {
    headers["Content-Type"] = "application/json";
    payload = JSON.stringify(body);
  }
  const res = await fetch("/api/" + path, { method, headers, body: payload });
  const type = res.headers.get("Content-Type") || "";
  const data = type.includes("json") ? await res.json() : await res.text();
  if (!res.ok) throw new ApiError((data && data.error) || `Request failed (${res.status})`, data && data.help);
  return data;
}

function notify(message, kind = "info", help = null) {
  const n = $("#notice");
  n.replaceChildren(message);
  if (help) {
    n.append(
      h("strong", { class: "help-title" }, help.title),
      h("p", {}, help.explanation),
      h("ol", {}, help.steps.map((step) => h("li", {}, step))),
    );
  }
  n.dataset.kind = kind;
  n.hidden = !message;
  // The notice sits at the top; errors from a step further down must not go unseen.
  if (message && kind === "error") n.scrollIntoView({ block: "nearest", behavior: "smooth" });
}

async function guarded(button, fn) {
  if (button) button.disabled = true;
  try {
    notify("");
    await fn();
  } catch (e) {
    notify(e.message, "error", e.help);
  } finally {
    if (button) button.disabled = false;
  }
}

const state = { status: null, devices: [], inventory: null, apps: [], packages: [], lastPlan: null };

// ---------------------------------------------------------------- navigation

const views = ["setup", "connect", "measure", "changes", "history", "tv"];

function showView() {
  notify("");
  const name = views.includes(location.hash.slice(1)) ? location.hash.slice(1) : "connect";
  for (const v of views) $(`#view-${v}`).hidden = v !== name;
  for (const a of document.querySelectorAll(".rail a")) {
    if (a.dataset.view === name) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  const loaders = { setup: loadSetup, measure: loadApps, changes: loadChanges, history: loadHistory, tv: () => loadCompanion($("#companion")) };
  if (loaders[name] && state.status) guarded(null, loaders[name]);
}
window.addEventListener("hashchange", () => {
  // A new link from a restarted Couchlab pasted into this tab only changes the
  // fragment; reload so the new session token is picked up.
  if (location.hash.includes("token=")) return location.reload();
  showView();
});

// --------------------------------------------------------------- the screen

function kb(v) {
  return v >= 1024 * 1024 ? `${(v / 1024 / 1024).toFixed(1)} GB` : `${Math.round(v / 1024)} MB`;
}
function val(inv, key) {
  const f = inv && inv[key];
  return f && f.status === "observed" ? f.value : null;
}
const platformName = { google_tv: "Google TV", android_tv: "Android TV", leanback_other: "Android TV (vendor launcher)", not_a_tv: "Not a TV device" };

function renderScreen() {
  const screen = $("#screen");
  const device = state.devices.find((d) => d.selected) || state.devices.find((d) => d.state === "device");
  const inv = state.inventory;
  if (!state.status || !state.status.adb.found) {
    screen.dataset.state = "off";
    $("#screen-state").textContent = "adb not found";
    $("#screen-title").textContent = "Couchlab needs Android platform-tools";
    $("#screen-detail").textContent = "Install Android SDK Platform-Tools, then set its location under Connect.";
    return;
  }
  if (!device) {
    screen.dataset.state = "off";
    $("#screen-state").textContent = "Standby";
    $("#screen-title").textContent = "No TV connected";
    $("#screen-detail").textContent = "Turn on debugging on the TV and connect it below.";
    return;
  }
  screen.dataset.state = "on";
  const plat = val(inv, "tv_platform");
  $("#screen-state").textContent = plat ? platformName[plat] || plat : "Connected";
  const maker = val(inv, "manufacturer");
  $("#screen-title").textContent = val(inv, "model") || device.model || "Android device";
  const parts = [];
  if (maker) parts.push(maker);
  const rel = val(inv, "android_release");
  if (rel) parts.push(`Android ${rel}`);
  const disp = val(inv, "display");
  if (disp) parts.push(`${disp.width} × ${disp.height}`);
  const ram = val(inv, "ram_total_kb");
  if (ram) parts.push(`${kb(ram)} memory`);
  $("#screen-detail").textContent = parts.join(", ");
}

// ------------------------------------------------------------------ connect

async function loadStatus() {
  state.status = await api("status");
  $("#version").textContent = `Version ${state.status.version}`;
  const a = state.status.adb;
  const box = $("#adb-status");
  box.replaceChildren(
    a.found
      ? h("p", {}, a.version || "adb found", h("small", { class: "hint block" }, `${a.path} (${a.source})`))
      : h("p", { class: "hint" }, a.error),
  );
  $("#adb-path").value = state.status.configured_adb_path || "";
}

async function loadDevices() {
  if (!state.status.adb.found) {
    state.devices = [];
    $("#device-list").replaceChildren(h("p", { class: "hint" }, "Set the adb location first."));
    renderScreen();
    return;
  }
  const { devices } = await api("devices");
  state.devices = devices;
  const list = $("#device-list");
  if (!devices.length) {
    list.replaceChildren(h("p", { class: "hint" }, "No devices yet. Connect over the network below, or plug in a USB cable."));
  } else {
    list.replaceChildren(
      h("ul", { class: "devices" }, devices.map((d) =>
        h("li", {},
          h("div", {}, d.model || d.serial, h("small", {}, `${d.serial}, ${d.state}`), d.help ? h("small", {}, d.help) : null),
          d.state === "device"
            ? h("button", { type: "button", class: d.selected ? "quiet" : "", disabled: d.selected, onclick: (e) => guarded(e.target, () => selectDevice(d.serial)) }, d.selected ? "In use" : "Use this TV")
            : null,
          d.network ? h("button", { type: "button", class: "quiet", onclick: (e) => guarded(e.target, () => disconnect(d.serial)) }, "Disconnect") : null,
        ))),
    );
  }
  const usable = devices.filter((d) => d.state === "device");
  if (usable.length === 1 || devices.some((d) => d.selected)) {
    try {
      state.inventory = await api("inventory");
      await loadDoctor();
    } catch (e) {
      state.inventory = null;
      notify(e.message, "error", e.help);
    }
  } else {
    state.inventory = null;
    $("#doctor").replaceChildren();
  }
  renderScreen();
}

const capText = { available: "works", limited: "limited", unavailable: "not available", unknown: "unknown" };

async function loadDoctor(target = $("#doctor")) {
  const { report, companion } = await api("doctor");
  const action = companion.action && companion.apk_found && companion.action !== "repair"
    ? h("p", { class: "hint" }, h("a", { href: "#tv" }, `${companion.action === "install" ? "Install" : "Update"} the Couchlab TV app`))
    : null;
  target.replaceChildren(...[
    h("h3", {}, "What works on this TV"),
    h("p", { class: "hint" }, `${report.platform_label}: detected from ${report.platform.evidence.join(", ")}. ${companion.reason}`),
    action,
    h("ul", { class: "list" }, report.capabilities.map((c) =>
      h("li", {}, h("div", {}, c.title, h("small", {}, c.reason), c.status === "unavailable" && c.requires ? h("small", {}, `Needs: ${c.requires}`) : null),
        h("span", { class: `tag ${c.status === "available" ? "low" : c.status === "limited" ? "medium" : "muted"}` }, capText[c.status])))),
  ].filter(Boolean));
}

async function selectDevice(serial) {
  await api("select", { method: "POST", body: { serial } });
  await loadDevices();
}

async function disconnect(serial) {
  await api("disconnect", { method: "POST", body: { serial } });
  await loadDevices();
}

$("#adb-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    await api("settings", { method: "POST", body: { adb_path: $("#adb-path").value } });
    await loadStatus();
    await loadDevices();
    notify("adb location saved.");
  });
});
$("#refresh-devices").addEventListener("click", (e) => guarded(e.target, loadDevices));
$("#connect-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    notify("Connecting… If the TV asks to allow debugging, accept it.");
    const r = await api("connect", { method: "POST", body: { address: $("#connect-address").value } });
    notify(r.message);
    await loadDevices();
  });
});
$("#pair-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    const r = await api("pair", { method: "POST", body: { address: $("#pair-address").value, code: $("#pair-code").value } });
    $("#pair-code").value = "";
    notify(`${r.message} Now connect using the address on the Wireless debugging screen.`);
  });
});

// -------------------------------------------------------------------- setup

function mb(bytes) {
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function connectedDevice() {
  return state.devices.find((d) => d.selected) || (state.devices.filter((d) => d.state === "device").length === 1 ? state.devices.find((d) => d.state === "device") : null);
}

async function loadSetup() {
  renderSetupAdb();
  renderPlatformSteps();
  const device = connectedDevice();
  $("#step-find").dataset.done = String(!!device);
  if (device && state.inventory) {
    await loadDoctor($("#setup-doctor"));
    $("#step-check").dataset.done = "true";
    await loadCompanion($("#setup-companion"));
  } else {
    $("#setup-doctor").replaceChildren(h("p", { class: "hint" }, "Connect a TV first."));
    $("#setup-companion").replaceChildren(h("p", { class: "hint" }, "Connect a TV first."));
  }
}

function renderSetupAdb() {
  const a = state.status.adb;
  const box = $("#setup-adb");
  $("#step-adb").dataset.done = String(a.found);
  if (a.found) {
    box.replaceChildren(h("p", {}, `Found: ${a.version || "adb"}`, h("small", { class: "hint block" }, a.path)));
    return;
  }
  box.replaceChildren(
    h("p", {}, "Couchlab can download it for you from Google (about 8 MB). You will see Google's licence first."),
    h("div", { class: "row" },
      h("button", { type: "button", onclick: (e) => guarded(e.target, showAdbOffer) }, "Get adb"),
      h("a", { href: "https://developer.android.com/tools/releases/platform-tools", target: "_blank", rel: "noreferrer" }, "Or download it yourself")),
    h("div", { id: "adb-offer" }));
}

async function showAdbOffer() {
  notify("Asking Google which version is current…");
  const offer = await api("adb/offer");
  notify("");
  const accept = h("input", { type: "checkbox", id: "adb-accept" });
  const go = h("button", { type: "button", disabled: true }, `Download ${mb(offer.size)} and install`);
  accept.addEventListener("change", () => (go.disabled = !accept.checked));
  go.addEventListener("click", () => guarded(go, async () => {
    notify(`Downloading platform-tools ${offer.revision} from Google…`);
    state.status = await api("adb/install", { method: "POST", body: { accept_license: true, license_sha1: offer.license_sha1 } });
    notify(`adb is installed in ${offer.install_dir}.`);
    await loadStatus();
    await loadDevices();
    await loadSetup();
  }));
  $("#adb-offer").replaceChildren(
    h("p", {}, `Android SDK Platform-Tools ${offer.revision}, ${mb(offer.size)}, from `, h("code", {}, offer.source)),
    h("p", { class: "hint" }, `It will be unpacked into ${offer.install_dir} and checked against the size and checksum Google publishes. This is the only time Couchlab uses the internet.`),
    h("p", { class: "license", tabindex: "0", "aria-label": "Google's licence" }, offer.license_text),
    h("label", { class: "check", for: "adb-accept" }, accept, "I have read and accept Google's Android SDK licence."),
    h("div", { class: "row" }, go));
}

const platformSteps = {
  google_tv: [
    "Settings → System → About → select “Android TV OS build” seven times until it says you are a developer.",
    "Settings → System → Developer options → turn on “USB debugging”.",
    "If there is “Wireless debugging”, turn it on too, then choose “Pair device with pairing code” and keep that screen open.",
    "Otherwise connect with the TV's IP address (Settings → Network & Internet → your network).",
  ],
  android_tv: [
    "Settings → Device Preferences → About → select “Build” seven times until it says you are a developer.",
    "Settings → Device Preferences → Developer options → turn on “USB debugging”, and “Network debugging” if it is offered.",
    "Android 11 and later: turn on “Wireless debugging” and choose “Pair device with pairing code”.",
    "Find the TV's IP address under Settings → Network & Internet.",
  ],
  fire_tv: [
    "Settings → My Fire TV → About → select the device name seven times (on older models, Developer Options is already listed).",
    "Settings → My Fire TV → Developer Options → turn on “ADB debugging”.",
    "Find the IP address under Settings → My Fire TV → About → Network, then enter it under Connect.",
    "Fire TV does not let other apps become the home screen; measurements and app changes work.",
  ],
  other: [
    "Open the TV's Settings and look for “About” (often under System or Device Preferences).",
    "Select the build number seven times to unlock Developer options, then turn on USB, Network or Wireless debugging there.",
    "Names differ between manufacturers. Couchlab will tell you which kind of TV it is once connected.",
  ],
};

function renderPlatformSteps() {
  const chosen = document.querySelector("input[name=platform]:checked");
  const box = $("#platform-steps");
  if (!chosen) {
    box.replaceChildren(h("p", { class: "hint" }, "Choose your kind of TV to see the steps. Menu names vary slightly between manufacturers."));
    return;
  }
  box.replaceChildren(h("ol", {}, platformSteps[chosen.value].map((s) => h("li", {}, s))),
    h("p", { class: "hint" }, "When you connect, the TV asks “Allow debugging?”. Choose “Always allow from this computer” and Allow."));
}
for (const r of document.querySelectorAll("input[name=platform]")) r.addEventListener("change", renderPlatformSteps);

const kindText = { pairing: "waiting for pairing", connect: "ready to connect", legacy: "network debugging" };

async function discover() {
  const r = await api("discover");
  const box = $("#discovered");
  if (!r.available) {
    box.replaceChildren(h("p", { class: "hint" }, r.message));
    return;
  }
  if (!r.services.length) {
    box.replaceChildren(h("p", { class: "hint" }, "No TV announced itself. On Android 11+, open Developer options → Wireless debugging on the TV and try again. Older TVs: enter the address under Connect."));
    return;
  }
  box.replaceChildren(h("ul", { class: "list" }, r.services.map((s) => {
    if (s.kind === "pairing") {
      const code = h("input", { inputmode: "numeric", maxlength: "6", placeholder: "6-digit code", "aria-label": `Pairing code for ${s.address}`, autocomplete: "off" });
      return h("li", {}, h("div", {}, s.address, h("small", {}, `${s.name}, ${kindText[s.kind]}`)), code,
        h("button", { type: "button", onclick: (e) => guarded(e.target, async () => {
          const res = await api("pair", { method: "POST", body: { address: s.address, code: code.value } });
          notify(`${res.message} Looking for the connection address…`);
          await discover();
        }) }, "Pair"));
    }
    return h("li", {}, h("div", {}, s.address, h("small", {}, `${s.name}, ${kindText[s.kind]}`)),
      h("button", { type: "button", onclick: (e) => guarded(e.target, async () => {
        notify("Connecting… If the TV asks to allow debugging, accept it.");
        const res = await api("connect", { method: "POST", body: { address: s.address } });
        notify(res.message);
        await loadDevices();
        await loadSetup();
      }) }, "Connect"));
  })));
}
$("#discover").addEventListener("click", (e) => guarded(e.target, discover));

$("#setup-finish").addEventListener("click", (e) => guarded(e.target, async () => {
  await api("setup", { method: "POST", body: { done: true } });
  state.status.setup_done = true;
  location.hash = "#connect";
}));

// ---------------------------------------------------------------- TV app

const companionText = {
  not_installed: "Not installed", outdated: "Update available", current: "Up to date", newer: "Newer than this Couchlab", incompatible: "Not available",
};

async function loadCompanion(target) {
  if (!connectedDevice() || !state.inventory) {
    target.replaceChildren(h("p", { class: "hint" }, "Connect a TV to see whether the app is installed."));
    return;
  }
  const c = await api("companion");
  const label = { install: "Install on the TV", update: "Update", repair: "Repair (reinstall)" }[c.action];
  target.replaceChildren(...[
    h("p", {}, h("strong", {}, companionText[c.state] || c.state), c.installed ? ` — version ${c.installed.version_name} installed` : "", h("small", { class: "hint block" }, c.reason)),
    c.action && !c.apk_found ? h("p", { class: "hint" }, "couchlab-tv.apk was not found next to Couchlab, so it cannot be installed from here.") : null,
    c.action && c.apk_found
      ? h("div", { class: "row" }, h("button", { type: "button", class: c.action === "repair" ? "quiet" : "", onclick: (e) => guarded(e.target, () => installCompanion(target, false)) }, label))
      : null,
  ].filter(Boolean));
}

async function installCompanion(target, uninstallFirst) {
  notify("Installing on the TV… Some TVs show a confirmation prompt; accept it.");
  try {
    const r = await api("companion/install", { method: "POST", body: { uninstall_first: uninstallFirst } });
    notify(r.installed ? `Couchlab TV ${r.installed.version_name} is installed.` : "The installer finished, but the app is not listed on the TV.", r.installed ? "info" : "error");
  } catch (e) {
    notify(e.message, "error", e.help);
    // A different signing key can only be fixed by removing the old app; offer it, never do it silently.
    if (/UPDATE_INCOMPATIBLE|signatures do not match/.test(e.message)) {
      const confirmBox = h("input", { type: "checkbox", id: "reinstall-confirm" });
      const btn = h("button", { type: "button", class: "danger", disabled: true }, "Uninstall and reinstall");
      confirmBox.addEventListener("change", () => (btn.disabled = !confirmBox.checked));
      btn.addEventListener("click", () => guarded(btn, () => installCompanion(target, true)));
      target.append(h("div", { class: "confirm" },
        h("label", { class: "check", for: "reinstall-confirm" }, confirmBox, "Remove the installed Couchlab TV app and its settings on the TV first."),
        h("div", { class: "row" }, btn)));
      return;
    }
    return;
  }
  await loadDevices();
  await loadCompanion(target);
}

$("#quit").addEventListener("click", (e) => guarded(e.target, async () => {
  await api("quit", { method: "POST", body: {} });
  document.body.replaceChildren(h("main", {}, h("h2", {}, "Couchlab has stopped."), h("p", { class: "lede" }, "You can close this tab. Start Couchlab again from the Start menu or with couchlab ui.")));
}));

// ------------------------------------------------------------------ measure

async function loadApps() {
  const picker = $("#app-picker");
  if (!state.inventory) {
    picker.replaceChildren(h("p", { class: "hint" }, "Connect a TV to see its apps."));
    return;
  }
  const { apps } = await api("apps");
  state.apps = apps;
  picker.replaceChildren(...apps.map((a) =>
    h("label", {}, h("input", { type: "checkbox", value: a.package }),
      h("span", {}, a.package, h("small", {}, a.couchlab ? "Couchlab" : a.system ? "pre-installed" : "installed by you")))));
  $("#ambient").disabled = !apps.some((a) => a.couchlab);
}

$("#measure-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    const packages = [...document.querySelectorAll("#app-picker input:checked")].map((i) => i.value);
    await api("diagnose", { method: "POST", body: { packages, runs: Number($("#runs").value), ambient: $("#ambient").checked, deep: $("#deep").checked } });
    $("#measure-start").disabled = true;
    pollJob();
  });
});

async function pollJob() {
  const box = $("#job");
  box.hidden = false;
  try {
    const job = await api("job");
    if (job.state === "running") {
      if (!box.querySelector("progress")) {
        const cancel = h("button", { type: "button", class: "quiet", onclick: (e) => guarded(e.target, async () => {
          await api("job/cancel", { method: "POST", body: {} });
          e.target.textContent = "Stopping…";
        }) }, "Cancel");
        box.replaceChildren(h("p", { id: "job-step" }), h("progress", {}), h("div", { class: "row" }, cancel));
      }
      $("#job-step").textContent = job.step;
      setTimeout(pollJob, 600);
      return;
    }
    $("#measure-start").disabled = false;
    box.hidden = true;
    box.replaceChildren();
    if (job.state === "cancelled") notify("Measurement cancelled. Nothing was saved; the app being tested was closed.");
    if (job.state === "failed") notify(job.error, "error");
    if (job.state === "done") await showDiagnosis(job.diagnosis_id, $("#result"));
  } catch (e) {
    $("#measure-start").disabled = false;
    box.hidden = true;
    notify(e.message, "error");
  }
}

function dotStrip(values, median) {
  const lo = Math.min(...values), hi = Math.max(...values);
  const span = hi - lo || 1;
  const pos = (v) => `${4 + ((v - lo) / span) * 92}%`;
  return h("div", { class: "dots", role: "img", "aria-label": `Samples from ${lo} to ${hi} ms` },
    values.map((v) => h("span", { style: { left: pos(v) }, title: `${v} ms` })),
    h("span", { class: "median", style: { left: pos(median) }, title: `median ${median} ms` }));
}

const evidenceText = { os_reported: "reported by Android", host_timed: "timed on this computer", renderer_counters: "renderer counters" };

function renderResult(r) {
  if (r.kind === "app_launch") {
    const s = r.summary;
    return h("div", { class: "measure" },
      h("h4", {}, `Cold launch: ${r.package}`),
      s ? h("p", {}, h("span", { class: "big" }, `${Math.round(s.median)} ms`), ` median of ${s.n} launches, middle half ${Math.round(s.q1)}–${Math.round(s.q3)} ms`) : h("p", {}, "No successful launches."),
      s ? dotStrip(r.samples.map((x) => x.total_ms), s.median) : null,
      h("details", {}, h("summary", {}, "How this was measured"),
        h("p", { class: "hint" }, `Force-stop, 1.5 s pause, then am start -W; ${evidenceText[r.evidence]}. One warm-up launch was discarded.`),
        r.failures.length ? h("p", { class: "hint" }, `Failed attempts: ${r.failures.join("; ")}`) : null));
  }
  if (r.kind === "shell_round_trip") {
    const s = r.summary;
    return h("div", { class: "measure" }, h("h4", {}, "Connection to the TV"),
      s ? h("p", {}, h("span", { class: "big" }, `${Math.round(s.median)} ms`), ` per command (median of ${s.n}), ${evidenceText[r.evidence]}`) : null);
  }
  if (r.kind === "memory_snapshot") {
    return h("div", { class: "measure" }, h("h4", {}, "Memory right now"),
      h("p", {}, r.mem_available_kb != null ? `${kb(r.mem_available_kb)} available of ${kb(r.mem_total_kb)}` : "Unavailable",
        r.process_count != null ? `, ${r.process_count} processes` : ""));
  }
  if (r.kind === "navigation") {
    const f = r.frames;
    return h("div", { class: "measure" }, h("h4", {}, "Menu navigation (Couchlab home screen)"),
      h("p", {}, h("span", { class: "big" }, `${f.janky_pct.toFixed(1)}%`), ` slow frames of ${f.total_frames} during ${r.key_events} remote key presses`),
      h("p", { class: "hint" }, `Frame time p50 ${f.p50_ms ?? "—"} ms, p90 ${f.p90_ms ?? "—"} ms. Measured on Couchlab's own screen as a proxy for how smoothly this TV draws menus; other apps may behave differently.`));
  }
  if (r.kind === "ambient_render") {
    const f = r.frames;
    return h("div", { class: "measure" }, h("h4", {}, "Ambient scene"),
      h("p", {}, h("span", { class: "big" }, `${f.janky_pct.toFixed(1)}%`), ` slow frames of ${f.total_frames} in ${r.duration_s} s`),
      h("p", { class: "hint" }, `Frame time p50 ${f.p50_ms ?? "—"} ms, p90 ${f.p90_ms ?? "—"} ms. App memory ${r.pss_kb ? kb(r.pss_kb) : "unavailable"}.`));
  }
  return null;
}

async function showDiagnosis(id, target) {
  const data = await api(`diagnoses/${id}`);
  const d = data.diagnosis;
  const findings = data.findings.length
    ? h("ul", { class: "findings" }, data.findings.map((f) =>
      h("li", { "data-severity": f.severity }, h("strong", {}, f.title),
        h("p", { class: "evidence" }, `${f.evidence} Confidence: ${f.confidence}.`), h("p", {}, f.action))))
    : h("p", { class: "hint" }, "No rule matched. Couchlab only judges what it measured.");
  const fields = h("table", {}, h("thead", {}, h("tr", {}, h("th", {}, "Field"), h("th", {}, "Value"), h("th", {}, "Source"))),
    h("tbody", {}, data.fields.map((f) => h("tr", {},
      h("td", {}, f.key),
      f.value === null ? h("td", { class: "unavailable" }, "Unavailable") : h("td", {}, f.value),
      h("td", { class: "unavailable" }, f.note)))));
  // replaceChildren() would print "null" for skipped parts, so they are filtered out.
  target.replaceChildren(...[
    h("h3", {}, `Results from ${new Date(d.created).toLocaleString()}`),
    h("h4", {}, "What Couchlab noticed"), findings,
    ...d.results.map(renderResult),
    d.scan ? h("div", {}, h("h4", {}, "Storage, memory and start-up apps"), renderScanTable(d.scan)) : null,
    d.errors.length ? h("div", {}, h("h4", {}, "Not measured"), h("ul", {}, d.errors.map((e) => h("li", {}, e)))) : null,
    h("details", {}, h("summary", {}, "Everything the TV reported"), fields),
    h("div", { class: "row" },
      h("select", { id: `fmt-${d.id}`, "aria-label": "Report format" },
        h("option", { value: "html" }, "Web page (.html)"), h("option", { value: "md" }, "Text (.md)"), h("option", { value: "json" }, "Data (.json)")),
      h("button", { type: "button", onclick: (e) => guarded(e.target, () => downloadReport(d.id)) }, "Download report"),
      h("button", { type: "button", class: "quiet", onclick: (e) => guarded(e.target, () => saveReport(d.id)) }, "Save to Couchlab folder")),
    h("label", { class: "check" }, h("input", { type: "checkbox", id: `ids-${d.id}` }), "Include serial numbers, addresses and the names of apps you installed"),
  ].filter(Boolean));
}

// ---------------------------------------------------------------- quick scan

function bytes(b) {
  if (b == null) return "—";
  if (b >= 1e9) return `${(b / 1e9).toFixed(2)} GB`;
  if (b >= 999.5e3) return `${Math.round(b / 1e6)} MB`;
  return b > 0 ? `${Math.max(1, Math.round(b / 1e3))} KB` : "0";
}

function renderFindings(findings) {
  return findings.length
    ? h("ul", { class: "findings" }, findings.map((f) =>
      h("li", { "data-severity": f.severity }, h("strong", {}, f.title),
        h("p", { class: "evidence" }, `${f.evidence} Confidence: ${f.confidence}.`), h("p", {}, f.action))))
    : h("p", { class: "hint" }, "No rule matched. Couchlab only judges what it measured.");
}

/** Sortable, filterable per-app table. Package names come from the TV and are rendered as text. */
function renderScanTable(scan) {
  const box = h("div", {});
  const view = { sort: "storage", filter: "all" };
  const keys = {
    storage: (a) => (a.apk_bytes ?? 0) + (a.data_bytes ?? 0) + (a.cache_bytes ?? 0),
    cache: (a) => a.cache_bytes ?? -1,
    memory: (a) => a.pss_kb ?? -1,
    name: null,
  };
  const filters = {
    all: () => true,
    user: (a) => !a.system,
    boot: (a) => a.starts_at_boot,
    running: (a) => a.pss_kb != null,
  };
  const sources = h("ul", { class: "hint sources" },
    [["Storage", scan.sizes], ["Memory", scan.memory], ["Start-up apps", scan.boot]].map(([label, s]) =>
      h("li", {}, `${label}: ${s.available ? s.note : `not available — ${s.note}`}`)));
  const sortSel = h("select", { "aria-label": "Sort apps" },
    h("option", { value: "storage" }, "Most storage"), h("option", { value: "cache" }, "Largest cache"),
    h("option", { value: "memory" }, "Most memory now"), h("option", { value: "name" }, "Name"));
  const filterSel = h("select", { "aria-label": "Show apps" },
    h("option", { value: "all" }, "All apps"), h("option", { value: "user" }, "Installed by you"),
    h("option", { value: "boot" }, "Start with the TV"), h("option", { value: "running" }, "Running now"));
  const table = h("div", {});
  const draw = () => {
    let rows = scan.apps.filter(filters[view.filter]);
    rows = view.sort === "name" ? rows.sort((a, b) => a.package.localeCompare(b.package)) : rows.sort((a, b) => keys[view.sort](b) - keys[view.sort](a));
    table.replaceChildren(h("table", {},
      h("thead", {}, h("tr", {}, h("th", {}, "App"), h("th", { class: "num" }, "Storage"), h("th", { class: "num" }, "Cache"), h("th", { class: "num" }, "Memory now"), h("th", {}, "Starts with TV"))),
      h("tbody", {}, rows.slice(0, 200).map((a) => h("tr", {},
        h("td", {}, a.package, h("small", { class: "hint block" }, [a.system ? "pre-installed" : "installed by you", a.disabled ? "disabled" : null].filter(Boolean).join(", "))),
        h("td", { class: "num" }, scan.sizes.available ? bytes(keys.storage(a)) : "—"),
        h("td", { class: "num" }, bytes(a.cache_bytes)),
        h("td", { class: "num" }, a.pss_kb != null ? `${Math.round(a.pss_kb / 1024)} MB` : "—"),
        h("td", {}, a.starts_at_boot ? "yes" : ""))))));
    if (rows.length > 200) table.append(h("p", { class: "hint" }, `Showing 200 of ${rows.length}.`));
  };
  sortSel.addEventListener("change", () => { view.sort = sortSel.value; draw(); });
  filterSel.addEventListener("change", () => { view.filter = filterSel.value; draw(); });
  const free = scan.data_free_kb != null ? h("p", {}, `Free storage: ${bytes(scan.data_free_kb * 1024)} of ${bytes(scan.data_total_kb * 1024)}.`) : null;
  box.append(...[free, sources, h("div", { class: "row" }, sortSel, filterSel), table].filter(Boolean));
  draw();
  return box;
}

$("#quick-scan").addEventListener("click", (e) => guarded(e.target, async () => {
  if (!state.inventory) throw new ApiError("Connect a TV first.");
  notify("Scanning…");
  const { scan, findings } = await api("scan", { method: "POST", body: {} });
  notify("");
  $("#scan-out").replaceChildren(h("h4", {}, "What Couchlab noticed"), renderFindings(findings), renderScanTable(scan));
}));

const formatTypes = { md: "text/markdown", html: "text/html", json: "application/json" };

async function downloadReport(id) {
  const ids = $(`#ids-${CSS.escape(id)}`)?.checked ? "1" : "0";
  const fmt = $(`#fmt-${CSS.escape(id)}`)?.value || "md";
  const body = await api(`diagnoses/${id}/report?identifiers=${ids}&format=${fmt}`);
  const text = typeof body === "string" ? body : JSON.stringify(body, null, 2);
  const url = URL.createObjectURL(new Blob([text], { type: formatTypes[fmt] }));
  const a = h("a", { href: url, download: `couchlab-${id}.${fmt}` });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

async function saveReport(id) {
  const identifiers = !!$(`#ids-${CSS.escape(id)}`)?.checked;
  const format = $(`#fmt-${CSS.escape(id)}`)?.value || "md";
  const r = await api(`diagnoses/${id}/export`, { method: "POST", body: { identifiers, format } });
  notify(`Report saved to ${r.path}`);
}

// ------------------------------------------------------------------ changes

const fitText = { available: null, already_applied: "already in place", unavailable: "not available on this TV" };
// Selected app changes in the app manager: package -> "disable" | "enable".
const selection = new Map();

async function exportProfile(id) {
  const file = await api(`profiles/${encodeURIComponent(id)}/export`);
  const url = URL.createObjectURL(new Blob([JSON.stringify(file, null, 2)], { type: "application/json" }));
  const a = h("a", { href: url, download: `couchlab-profile-${id}.json` });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

$("#profile-import").addEventListener("change", (e) => guarded(null, async () => {
  const file = e.target.files[0];
  e.target.value = "";
  if (!file) return;
  if (file.size > 64 * 1024) throw new ApiError("That file is too large to be a Couchlab profile.");
  const p = await api("profiles/import", { method: "POST", body: await file.text(), raw: true });
  notify(`Imported “${p.title}”. Review it before applying: Couchlab checks it against your TV.`);
  await loadChanges();
}));

function userProfileCard(p) {
  return h("div", { class: "profile" },
    h("div", {}, h("strong", {}, p.title), h("span", { class: "tag muted spaced" }, "imported"),
      p.description ? h("p", {}, p.description) : h("span", {}),
      h("p", {}, p.changes.map(describe).join("; "))),
    h("div", { class: "row" },
      h("button", { type: "button", disabled: !state.inventory, onclick: () => openOptimize({ ...p, accepts_packages: false }) }, "Optimize"),
      h("button", { type: "button", class: "quiet", onclick: (e) => guarded(e.target, () => makePlan({ profile: p.id })) }, "Review"),
      h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, () => exportProfile(p.id)) }, "Export"),
      h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, async () => {
        if (!confirm(`Delete the imported profile “${p.title}”?`)) return;
        await api(`profiles/${encodeURIComponent(p.id)}`, { method: "DELETE" });
        await loadChanges();
      }) }, "Delete")));
}

async function loadChanges() {
  const { profiles, fits, user_profiles } = await api("profiles");
  state.profiles = profiles;
  const fitOf = (id) => (fits || []).find((f) => f.id === id);
  $("#profiles").replaceChildren(...profiles.map((p) => {
    const fit = fitOf(p.id);
    const unavailable = fit && fit.availability === "unavailable";
    const tags = [
      p.experimental ? "experimental" : null,
      fit && fit.one_time ? "one-time action" : null,
      fit && fit.reversible && p.changes.length ? "reversible" : null,
      fit ? fitText[fit.availability] : null,
    ].filter(Boolean);
    return h("div", { class: `profile ${unavailable ? "blocked" : ""}` },
      h("div", {},
        h("strong", {}, p.title), ...tags.map((t) => h("span", { class: `tag ${t === "experimental" ? "medium" : "muted"} spaced` }, t)),
        h("p", {}, p.description),
        unavailable && fit.reason ? h("p", {}, `Why: ${fit.reason}`) : null,
        ...(fit ? fit.notes : []).map((n) => h("p", { class: "hint" }, n)),
        p.accepts_packages ? h("p", { class: "hint" }, "You choose which apps to disable.") : null),
      h("div", { class: "row" },
        h("button", { type: "button", disabled: unavailable || !state.inventory, onclick: () => openOptimize(p) }, "Optimize"),
        p.changes.length ? h("button", { type: "button", class: "quiet", disabled: unavailable, onclick: (e) => guarded(e.target, () => makePlan({ profile: p.id })) }, "Review") : null,
        p.changes.length ? h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, () => exportProfile(p.id)) }, "Export") : null));
  }), ...(user_profiles || []).map(userProfileCard));
  if (!state.inventory) {
    $("#package-list").replaceChildren(h("p", { class: "hint" }, "Connect a TV to list its apps."));
    return;
  }
  const r = await api("apps/manage");
  state.manage = r;
  renderPackages();
}

function appStorage(a) {
  return (a.apk_bytes ?? 0) + (a.data_bytes ?? 0) + (a.cache_bytes ?? 0);
}

function renderPackages() {
  if (!state.manage) return;
  const q = $("#pkg-filter").value.trim().toLowerCase();
  const show = $("#app-show").value;
  const sort = $("#app-sort").value;
  const keep = { enabled: (a) => !a.disabled, disabled: (a) => a.disabled, user: (a) => !a.system, all: () => true }[show];
  let rows = state.manage.apps.filter((a) => keep(a) && (!q || a.package.toLowerCase().includes(q)));
  if (sort === "storage") rows.sort((a, b) => appStorage(b) - appStorage(a));
  else if (sort === "memory") rows.sort((a, b) => (b.pss_kb ?? -1) - (a.pss_kb ?? -1));
  else rows.sort((a, b) => a.package.localeCompare(b.package));
  const toggle = (pkg, action, on) => { if (on) selection.set(pkg, action); else selection.delete(pkg); updateSelectionCount(); };
  $("#package-list").replaceChildren(h("ul", { class: "list apps" }, rows.slice(0, 300).map((a) => {
    const act = a.actions;
    const action = a.disabled ? "enable" : "disable";
    const reason = a.disabled ? act.enable : act.disable;
    const box = h("input", { type: "checkbox", checked: selection.get(a.package) === action, disabled: !!reason, "aria-label": `${action === "enable" ? "Enable" : "Disable"} ${a.package}` });
    box.addEventListener("change", () => toggle(a.package, action, box.checked));
    const facts = [
      a.system ? "pre-installed" : "installed by you",
      a.disabled ? "disabled" : null,
      state.manage.sizes.available ? bytes(appStorage(a)) : null,
      a.pss_kb != null ? `${Math.round(a.pss_kb / 1024)} MB memory now` : null,
      a.starts_at_boot ? "starts with the TV" : null,
    ].filter(Boolean).join(" · ");
    const details = h("div", { class: "app-details" });
    return h("li", {},
      h("label", { class: `check ${reason ? "locked" : ""}` }, box,
        h("span", {}, a.package, h("small", {}, facts),
          reason ? h("small", {}, `Cannot ${action}: ${reason}`) : act.risk && !a.disabled ? h("small", {}, `Disabling: ${act.risk} risk`) : null,
          details)),
      h("button", { type: "button", class: "quiet small", disabled: !!act.launch, title: act.launch || "", onclick: (e) => guarded(e.target, async () => {
        await api(`apps/${encodeURIComponent(a.package)}/launch`, { method: "POST", body: {} });
        notify(`Opened ${a.package} on the TV.`);
      }) }, "Open on TV"),
      h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, async () => {
        const d = await api(`apps/${encodeURIComponent(a.package)}`);
        details.replaceChildren(h("small", {}, [
          d.version_name ? `Version ${d.version_name}` : null, d.version_code != null ? `code ${d.version_code}` : null,
          d.last_update ? `updated ${d.last_update}` : null, d.target_sdk ? `targets API ${d.target_sdk}` : null,
        ].filter(Boolean).join(", ") || "No version information."));
      }) }, "Details"));
  })), rows.length > 300 ? h("p", { class: "hint" }, `Showing 300 of ${rows.length}; search to narrow down.`) : h("span", {}));
  updateSelectionCount();
}

function updateSelectionCount() {
  $("#selection-count").textContent = selection.size ? `${selection.size} selected` : "";
}

for (const id of ["#pkg-filter", "#app-sort", "#app-show"]) $(id).addEventListener("input", renderPackages);
$("#plan-disable").addEventListener("click", (e) => {
  const disable = [...selection].filter(([, a]) => a === "disable").map(([p]) => p);
  const enable = [...selection].filter(([, a]) => a === "enable").map(([p]) => p);
  if (!disable.length && !enable.length) return notify("Select at least one app first.", "error");
  guarded(e.target, () => makePlan({ disable, enable }));
});

// ------------------------------------------------------- one-click optimize

let optimizeProfile = null;

function openOptimize(p) {
  optimizeProfile = p;
  $("#optimize-setup").hidden = false;
  $("#optimize-title").textContent = `Optimize: ${p.title}`;
  const userApps = (state.manage ? state.manage.apps : []).filter((a) => !a.disabled && !a.system && !a.actions.disable);
  $("#optimize-disable").replaceChildren(...(p.accepts_packages
    ? [h("fieldset", {}, h("legend", {}, "Apps to disable (only ones you do not use)"),
      userApps.length
        ? h("div", { class: "picker" }, userApps.map((a) => h("label", {}, h("input", { type: "checkbox", value: a.package, class: "opt-disable" }),
          h("span", {}, a.package, h("small", {}, [state.manage.sizes.available ? bytes(appStorage(a)) : null, a.pss_kb != null ? `${Math.round(a.pss_kb / 1024)} MB memory now` : "not running"].filter(Boolean).join(" · "))))))
        : h("p", { class: "hint" }, "No apps installed by you can be disabled."))]
    : []));
  const tvApps = (state.manage ? state.manage.apps : []).filter((a) => a.tv_app && !a.disabled);
  $("#optimize-measure").replaceChildren(...tvApps.map((a) => h("label", {}, h("input", { type: "checkbox", value: a.package, class: "opt-measure" }), h("span", {}, a.package))));
  $("#optimize-setup").scrollIntoView({ block: "start", behavior: "smooth" });
}
$("#optimize-close").addEventListener("click", () => ($("#optimize-setup").hidden = true));

$("#optimize-start").addEventListener("click", (e) => guarded(e.target, async () => {
  const disable = [...document.querySelectorAll(".opt-disable:checked")].map((i) => i.value);
  const measure = [...document.querySelectorAll(".opt-measure:checked")].map((i) => i.value);
  if (measure.length > 3) throw new ApiError("Choose at most 3 apps to time.");
  await api("optimize", { method: "POST", body: { profile: optimizeProfile.id, disable, measure } });
  $("#optimize-setup").hidden = true;
  pollOptimize();
}));

async function pollOptimize() {
  const box = $("#optimize-job");
  box.hidden = false;
  let job;
  try {
    job = await api("job");
  } catch (e) {
    notify(e.message, "error");
    return;
  }
  const cancelBtn = () => h("button", { type: "button", class: "quiet", onclick: (e) => guarded(e.target, () => api("job/cancel", { method: "POST", body: {} })) }, "Cancel");
  if (job.state === "running") {
    if (!box.querySelector("progress")) box.replaceChildren(h("p", { id: "opt-step" }), h("progress", {}), h("div", { class: "row" }, cancelBtn()));
    $("#opt-step").textContent = job.step;
    setTimeout(pollOptimize, 600);
    return;
  }
  if (job.state === "awaiting_confirmation") {
    if (!box.querySelector(".confirm")) {
      const applicable = job.items.filter((i) => !i.blocked && !(i.no_op && i.reversible));
      const confirmBox = h("input", { type: "checkbox", id: "opt-confirm" });
      const go = h("button", { type: "button", class: "danger", disabled: true }, `Apply ${applicable.length} change${applicable.length === 1 ? "" : "s"} and measure again`);
      confirmBox.addEventListener("change", () => (go.disabled = !confirmBox.checked));
      go.addEventListener("click", () => guarded(go, () => api("optimize/confirm", { method: "POST", body: { confirmed: true } })));
      box.replaceChildren(h("h3", {}, "Measured. Review the plan"), h("p", { class: "hint" }, "Nothing has been changed yet."),
        ...job.items.map(planItem),
        h("div", { class: "confirm" },
          h("label", { class: "check", for: "opt-confirm" }, confirmBox, "I understand these changes affect my TV and that I can undo them."),
          h("div", { class: "row" }, go, cancelBtn())));
    }
    setTimeout(pollOptimize, 800);
    return;
  }
  box.replaceChildren();
  box.hidden = true;
  if (job.state === "cancelled") notify("Optimization cancelled. Nothing was changed on the TV.");
  if (job.state === "failed") notify(job.error, "error", null);
  if (job.state === "optimized") await showOptimized(job);
  await loadChanges();
}

async function showOptimized(job) {
  const md = await api(`compare?before=${encodeURIComponent(job.baseline_id)}&after=${encodeURIComponent(job.after_id)}`);
  const journal = await api(`journals/${job.journal_id}`);
  const undo = h("button", { type: "button", onclick: (e) => guarded(e.target, async () => {
    const j = await api(`journals/${job.journal_id}/restore`, { method: "POST", body: {} });
    $("#plan").replaceChildren(h("h3", {}, "Undo result"), renderJournal(j));
    notify("Undo finished.");
  }) }, "Undo these changes");
  $("#plan").replaceChildren(h("h3", {}, "Result"), renderJournal(journal), renderMarkdown(md), h("div", { class: "row" }, undo));
  notify("Done. Compare the numbers below; undo any time here or under History.");
  $("#plan").scrollIntoView({ block: "start", behavior: "smooth" });
}

function planItem(i) {
  return h("div", { class: `plan-item ${i.blocked ? "blocked" : ""}` },
    h("strong", {}, i.summary), " ",
    i.blocked ? h("span", { class: "tag muted" }, "won't apply")
      : i.no_op && i.reversible ? h("span", { class: "tag muted" }, "already set")
      : h("span", { class: `tag ${i.risk}` }, `${i.risk} risk${i.reversible ? "" : ", one-time"}`),
    i.blocked ? h("p", {}, i.blocked) : h("p", {}, i.explanation),
    i.note ? h("p", { class: "hint" }, i.note) : h("span", {}),
    i.blocked ? h("span", {}) : h("p", { class: "hint" }, `Undo: ${i.restore}`));
}

async function makePlan(req) {
  const { items } = await api("plan", { method: "POST", body: req });
  state.lastPlan = items;
  const applicable = items.filter((i) => !i.blocked && !i.no_op);
  const confirmBox = h("input", { type: "checkbox", id: "plan-confirm" });
  const applyBtn = h("button", { type: "button", class: "danger", disabled: true }, `Apply ${applicable.length} change${applicable.length === 1 ? "" : "s"}`);
  confirmBox.addEventListener("change", () => (applyBtn.disabled = !confirmBox.checked || !applicable.length));
  applyBtn.addEventListener("click", () => guarded(applyBtn, () => applyPlan(applicable)));
  $("#plan").replaceChildren(
    h("h3", {}, "Plan"),
    ...items.map(planItem),
    applicable.length
      ? h("div", { class: "confirm" },
        h("label", { class: "check", for: "plan-confirm" }, confirmBox, "I understand these changes affect my TV and that I can undo them from History."),
        h("div", { class: "row" }, applyBtn))
      : h("p", { class: "hint" }, "Nothing to apply."));
}

async function applyPlan(items) {
  const { journal } = await api("apply", { method: "POST", body: { changes: items.map((i) => i.change), confirmed: true } });
  $("#plan").replaceChildren(h("h3", {}, "Result"), renderJournal(journal));
  notify("Changes applied. Undo them any time from History.");
  selection.clear();
  await loadChanges();
}

const statusText = {
  applied: "applied", pending: "unknown (interrupted)", failed: "failed", skipped: "skipped",
  restored: "undone", restore_failed: "undo failed", restore_skipped: "left as is",
};

function renderJournal(j) {
  return h("ul", { class: "list" }, j.entries.map((e) =>
    h("li", {}, h("div", {}, describe(e.change), h("small", {}, e.message)),
      h("span", { class: `tag ${["failed", "restore_failed", "pending"].includes(e.status) || (e.status === "applied" && !e.verified) ? "high" : "muted"}` },
        statusText[e.status] + (e.verified ? ", checked" : "")))));
}

function describe(c) {
  if (c.type === "disable_package") return `Disable ${c.package}`;
  if (c.type === "enable_package") return `Enable ${c.package}`;
  if (c.type === "close_background_apps") return "Close apps running in the background";
  if (c.type === "set_setting") return `Set ${c.namespace} ${c.key} to ${c.value}`;
  if (c.type === "set_home_activity") return `Home screen: ${c.component}`;
  return c.type;
}

// ------------------------------------------------------------------ history

// Registry key of the TV the History view is filtered to, or null for all.
let historyDevice = null;

async function loadHistory() {
  const q = historyDevice ? `?device=${encodeURIComponent(historyDevice)}` : "";
  const [{ devices }, { diagnoses, keep_history }, { journals }] = await Promise.all([api("registry"), api(`diagnoses${q}`), api(`journals${q}`)]);
  $("#keep-history").checked = keep_history;
  const names = Object.fromEntries(devices.map((d) => [d.key, d.name]));

  $("#registry").replaceChildren(devices.length
    ? h("ul", { class: "list" }, devices.map((d) => {
      const name = h("input", { value: d.name, "aria-label": `Name of ${d.model}`, maxlength: "60" });
      return h("li", {},
        h("div", {}, name, h("small", {}, [d.model, d.platform, d.connected ? "connected now" : `last seen ${new Date(d.last_seen).toLocaleString()}`,
          d.journals_with_changes ? `${d.journals_with_changes} journal(s) with changes you can undo` : null].filter(Boolean).join(" · "))),
        h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, async () => {
          await api(`registry/${d.key}`, { method: "POST", body: { name: name.value } });
          notify("Name saved.");
        }) }, "Save name"),
        h("button", { type: "button", class: historyDevice === d.key ? "small" : "quiet small", onclick: (e) => guarded(e.target, async () => {
          historyDevice = historyDevice === d.key ? null : d.key;
          await loadHistory();
        }) }, historyDevice === d.key ? "Show all TVs" : "Only this TV"));
    }))
    : h("p", { class: "hint" }, "No TV yet. Connect one under Connect."));

  const ok = diagnoses.filter((d) => !d.error);
  const label = (d) => `${new Date(d.created).toLocaleString()}, ${names[d.device_key] || d.model}`;
  $("#diagnoses").replaceChildren(diagnoses.length
    ? h("ul", { class: "list" }, diagnoses.map((d) =>
      h("li", {}, h("div", {}, d.error ? d.id : label(d),
        h("small", {}, d.error ? d.error : [`${d.measurements} measurements`, d.scan ? "with quick scan" : null, d.saved ? null : "not saved (history is off)"].filter(Boolean).join(" · "))),
        d.error ? h("span", {}) : h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, () => showDiagnosis(d.id, $("#compare-out"))) }, "Open"),
        h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, async () => {
          if (!confirm("Delete this measurement?")) return;
          await api(`diagnoses/${encodeURIComponent(d.id)}`, { method: "DELETE" });
          await loadHistory();
        }) }, "Delete"))))
    : h("p", { class: "hint" }, "No measurements yet. Run one under Measure."));
  for (const sel of ["#cmp-before", "#cmp-after"]) {
    $(sel).replaceChildren(...ok.map((d) => h("option", { value: d.id }, label(d))));
  }
  if (ok.length > 1) $("#cmp-before").selectedIndex = 1;
  $("#compare-form").hidden = ok.length < 2;

  $("#journals").replaceChildren(journals.length
    ? h("ul", { class: "list" }, journals.map((j) =>
      h("li", {}, h("div", {}, j.error ? j.id : `${new Date(j.created).toLocaleString()}, ${names[j.device_key] || j.model}`,
        h("small", {}, j.error || [`${j.entries} change(s)`, j.restorable ? `${j.restorable} can be undone` : "nothing left to undo",
          j.restored_at ? `undone ${new Date(j.restored_at).toLocaleString()}` : null].filter(Boolean).join(" · "))),
        h("button", { type: "button", class: "quiet small", onclick: (e) => guarded(e.target, () => openJournal(j.id)) }, "Details"),
        !j.error && j.restorable ? h("button", { type: "button", class: "small", onclick: (e) => guarded(e.target, () => restoreJournal(j.id, null)) }, "Undo all") : h("span", {}))))
    : h("p", { class: "hint" }, historyDevice ? "No changes on this TV." : "No changes have been made with Couchlab."));
}

function priorText(p) {
  if (!p) return "—";
  if (p.type === "package_enabled") return p.enabled ? "enabled" : "disabled";
  if (p.type === "setting") return p.value ?? "not set";
  if (p.type === "home") return p.component ?? "none selected";
  return p.type;
}

function newText(c) {
  if (c.type === "disable_package") return "disabled";
  if (c.type === "enable_package") return "enabled";
  if (c.type === "set_setting") return c.value;
  if (c.type === "set_home_activity") return c.component;
  return "one-time action";
}

function changeTarget(c) {
  if (c.package) return c.package;
  if (c.key) return `${c.namespace} ${c.key}`;
  if (c.type === "set_home_activity") return "Home screen";
  return "Background apps";
}

async function openJournal(id) {
  const j = await api(`journals/${id}`);
  const restorable = new Set(j.entries.map((e, i) => (e.prior && ["applied", "pending", "restore_failed"].includes(e.status) ? i : -1)).filter((i) => i >= 0));
  const boxes = new Map();
  const table = h("table", {},
    h("thead", {}, h("tr", {}, h("th", {}, ""), h("th", {}, "What"), h("th", {}, "Before"), h("th", {}, "After"), h("th", {}, "When"), h("th", {}, "Status"))),
    h("tbody", {}, j.entries.map((e, i) => {
      const box = restorable.has(i) ? h("input", { type: "checkbox", "aria-label": `Undo ${changeTarget(e.change)}` }) : null;
      if (box) boxes.set(i, box);
      return h("tr", {},
        h("td", {}, box || ""),
        h("td", {}, changeTarget(e.change), h("small", { class: "hint block" }, e.message)),
        h("td", {}, priorText(e.prior)),
        h("td", {}, newText(e.change)),
        h("td", {}, new Date(e.at).toString() === "Invalid Date" ? e.at : new Date(e.at).toLocaleString()),
        h("td", {}, h("span", { class: `tag ${["failed", "restore_failed", "pending"].includes(e.status) || (e.status === "applied" && !e.verified) ? "high" : "muted"}` },
          statusText[e.status] + (e.verified ? ", checked" : ""))));
    })));
  const undoSelected = h("button", { type: "button", onclick: (ev) => guarded(ev.target, async () => {
    const entries = [...boxes].filter(([, b]) => b.checked).map(([i]) => i);
    if (!entries.length) throw new ApiError("Tick the entries to undo first.");
    await restoreJournal(id, entries);
  }) }, "Undo selected");
  const del = h("button", { type: "button", class: "quiet", onclick: (ev) => guarded(ev.target, async () => {
    if (!confirm("Delete this journal? It has nothing left to undo.")) return;
    await api(`journals/${encodeURIComponent(id)}`, { method: "DELETE" });
    $("#journal-out").replaceChildren();
    await loadHistory();
  }) }, "Delete journal");
  $("#journal-out").replaceChildren(h("h3", {}, `Changes from ${new Date(j.created).toLocaleString()}`), table,
    h("div", { class: "row" }, ...(restorable.size ? [undoSelected] : [del])));
}

async function restoreJournal(id, entries) {
  const j = await api(`journals/${id}/restore`, { method: "POST", body: entries ? { entries } : {} });
  notify("Undo finished. Entries marked 'left as is' were changed by something else after Couchlab and were not touched.");
  await loadHistory();
  await openJournal(j.id);
}

$("#keep-history").addEventListener("change", (e) => guarded(e.target, async () => {
  await api("preferences", { method: "POST", body: { keep_history: e.target.checked } });
  notify(e.target.checked ? "New measurements will be kept." : "New measurements are shown but not saved. Existing ones stay until you delete them.");
}));
$("#delete-history").addEventListener("click", (e) => guarded(e.target, async () => {
  if (!confirm("Delete all measurements, scans and saved reports from this computer?")) return;
  const r = await api("data/delete", { method: "POST", body: { what: "history" } });
  notify(`Deleted ${r.removed} file(s).`);
  await loadHistory();
}));
$("#delete-everything").addEventListener("click", (e) => guarded(e.target, async () => {
  if (!confirm("Delete all Couchlab data on this computer? Journals with changes you can still undo are kept.")) return;
  const r = await api("data/delete", { method: "POST", body: { what: "everything" } });
  notify(`Deleted ${r.removed} file(s).${r.kept_journals ? ` Kept ${r.kept_journals} journal(s) with changes you can still undo.` : ""}`);
  await loadHistory();
}));

$("#compare-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    const before = $("#cmp-before").value, after = $("#cmp-after").value;
    if (!before || !after || before === after) throw new ApiError("Choose two different measurements.");
    const md = await api(`compare?before=${encodeURIComponent(before)}&after=${encodeURIComponent(after)}`);
    $("#compare-out").replaceChildren(renderMarkdown(md));
  });
});

/** Renders the small Markdown subset Couchlab itself produces. */
function renderMarkdown(md) {
  const root = h("div", { class: "md" });
  const lines = md.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (l.startsWith("|")) {
      const rows = [];
      while (i < lines.length && lines[i].startsWith("|")) rows.push(lines[i++]);
      i--;
      const cells = (r) => r.slice(1, -1).split("|").map((c) => c.trim());
      root.append(h("table", {}, h("thead", {}, h("tr", {}, cells(rows[0]).map((c) => h("th", {}, c)))),
        h("tbody", {}, rows.slice(2).map((r) => h("tr", {}, cells(r).map((c) => h("td", {}, c)))))));
    } else if (l.startsWith("## ")) root.append(h("h2", {}, l.slice(3)));
    else if (l.startsWith("### ")) root.append(h("h3", {}, l.slice(4)));
    else if (l.startsWith("- ")) root.append(h("p", {}, l.slice(2)));
    else if (l.startsWith("> ")) root.append(h("p", { class: "notice" }, l.slice(2)));
    else if (l.trim()) root.append(h("p", {}, l));
  }
  return root;
}

// ------------------------------------------------------------------- TV app

for (const b of document.querySelectorAll("[data-open]")) {
  b.addEventListener("click", () => guarded(b, async () => {
    await api("tv/open", { method: "POST", body: { target: b.dataset.open } });
    notify("Opened on the TV.");
  }));
}
$("#wallpaper-form").addEventListener("submit", (e) => {
  e.preventDefault();
  guarded(e.submitter, async () => {
    const file = $("#wallpaper-file").files[0];
    if (!file) throw new ApiError("Choose an image first.");
    if (file.size > 25 * 1024 * 1024) throw new ApiError("The image is larger than 25 MB.");
    const r = await api(`wallpaper?name=${encodeURIComponent(file.name)}`, { method: "POST", body: file, raw: true });
    notify(`Sent to ${r.remote}.`);
  });
});

// --------------------------------------------------------------------- boot

(async () => {
  try {
    await loadStatus();
    // First run: start in the setup assistant unless the link asked for a page.
    if (!state.status.setup_done && (location.hash === "" || location.hash === "#connect")) {
      history.replaceState(null, "", location.pathname + "#setup");
    }
    await loadDevices().catch((e) => notify(e.message, "error", e.help));
    showView();
  } catch (e) {
    showView();
    notify(e.message, "error", e.help);
  }
  renderScreen();
})();
