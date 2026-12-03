const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);

const state = {
  lang: "en",
  info: null,
  busy: false,
  installDir: "",
  lastBytes: 0,
  lastTick: 0,
  speed: 0,
};

const LOCALES = { en: "en-US", ar: "ar", fr: "fr-FR" };

/* ---------- small helpers ---------- */

function t(key) {
  return (STRINGS[state.lang] && STRINGS[state.lang][key]) || STRINGS.en[key] || key;
}

function el(tag, props = {}, ...kids) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") node.className = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  for (const kid of kids) node.append(kid);
  return node;
}

function errorText(err) {
  const code = typeof err === "string" ? err : "failed";
  const key = "err_" + code;
  return STRINGS.en[key] ? t(key) : String(err);
}

function toast(message, kind = "info") {
  const node = el("div", { class: "toast " + kind }, message);
  $("toasts").append(node);
  setTimeout(() => node.remove(), 4500);
}

function formatBytes(n) {
  if (!n) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(n) / Math.log(1024)), units.length - 1);
  const value = n / Math.pow(1024, i);
  return value.toLocaleString(LOCALES[state.lang], { maximumFractionDigits: i > 1 ? 1 : 0 }) + " " + units[i];
}

/* ---------- language and theme ---------- */

function applyLanguage() {
  const root = document.documentElement;
  root.lang = state.lang;
  root.dir = state.lang === "ar" ? "rtl" : "ltr";

  document.querySelectorAll("[data-i18n]").forEach((n) => (n.textContent = t(n.dataset.i18n)));
  document.querySelectorAll("[data-i18n-ph]").forEach((n) => (n.placeholder = t(n.dataset.i18nPh)));
  document.querySelectorAll("[data-lang]").forEach((b) => b.classList.toggle("on", b.dataset.lang === state.lang));

  if (state.info) renderGame();
  renderRecent();
  loadLibrary();
}

async function setLanguage(lang) {
  if (lang === state.lang) return;
  state.lang = lang;
  localStorage.setItem("sd.lang", lang);
  applyLanguage();
  try {
    await invoke("set_settings", { settings: { lang, installDir: state.installDir } });
  } catch (_) {}

  // refresh the store text in the new language
  if (state.info) {
    try {
      state.info = await invoke("game_info", { appId: state.info.appId, lang });
      renderGame();
    } catch (_) {}
  }
}

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("sd.theme", theme);
}

/* ---------- navigation ---------- */

function showView(name) {
  document.querySelectorAll(".view").forEach((v) => v.classList.toggle("active", v.id === "view-" + name));
  document.querySelectorAll(".nav-item").forEach((b) => b.classList.toggle("active", b.dataset.view === name));
  if (name === "library") loadLibrary();
}

/* ---------- lookup ---------- */

function recentList() {
  try {
    return JSON.parse(localStorage.getItem("sd.recent") || "[]");
  } catch (_) {
    return [];
  }
}

function remember(info) {
  const list = recentList().filter((r) => r.id !== info.appId);
  list.unshift({ id: info.appId, name: info.name });
  localStorage.setItem("sd.recent", JSON.stringify(list.slice(0, 6)));
  renderRecent();
}

function renderRecent() {
  const box = $("recent");
  box.replaceChildren();
  for (const item of recentList()) {
    box.append(
      el("button", {
        type: "button",
        onclick: () => {
          $("query").value = String(item.id);
          lookup();
        },
      }, item.name || String(item.id))
    );
  }
}

async function lookup() {
  const raw = $("query").value.trim();
  if (!raw) return;

  const id = await invoke("parse_input", { input: raw });
  if (id == null) {
    toast(t("err_bad_input"), "error");
    return;
  }

  $("lookup-btn").disabled = true;
  try {
    state.info = await invoke("game_info", { appId: id, lang: state.lang });
    renderGame();
    remember(state.info);
  } catch (err) {
    toast(errorText(err), "error");
  } finally {
    $("lookup-btn").disabled = false;
  }
}

function renderGame() {
  const g = state.info;
  $("game").classList.remove("hidden");
  $("account").classList.remove("hidden");
  $("actions").classList.remove("hidden");

  $("game-img").src = g.image;
  $("game-name").textContent = g.name;
  $("game-desc").textContent = g.description;

  const price = $("game-price");
  price.textContent = g.isFree ? t("dl_free") : g.price || "—";
  price.classList.toggle("free", g.isFree);

  const tags = $("game-tags");
  tags.replaceChildren(...g.genres.map((x) => el("span", {}, x)));
  if (!g.windows) tags.append(el("span", {}, t("dl_no_windows")));

  $("game-dev").textContent = g.developers.length ? `${t("dl_by")}: ${g.developers.join(", ")}` : "";
  $("game-date").textContent = g.release ? `${t("dl_released")}: ${g.release}` : "";

  $("acc-hint").textContent = g.isFree ? t("acc_hint_free") : t("acc_hint_paid");
  $("account").open = !g.isFree;
}

/* ---------- download ---------- */

function setBusy(on) {
  state.busy = on;
  $("start").classList.toggle("hidden", on);
  $("cancel").classList.toggle("hidden", !on);
  $("progress").classList.toggle("hidden", !on && $("progress").dataset.used !== "1");
  $("lookup-btn").disabled = on;
}

async function startDownload() {
  if (!state.info || state.busy) return;

  const field = (id) => $(id).value.trim() || null;
  const req = {
    appId: state.info.appId,
    lang: state.lang,
    username: field("acc-user"),
    password: $("acc-pass").value || null,
    guardCode: field("acc-guard"),
  };

  $("log").textContent = "";
  $("progress").dataset.used = "1";
  state.lastBytes = 0;
  state.lastTick = 0;
  state.speed = 0;
  showProgress({ percent: 0, done: 0, total: 0, stage: "starting" });
  setBusy(true);

  try {
    await invoke("start_download", { req });
  } catch (err) {
    setBusy(false);
    $("progress").classList.add("hidden");
    $("progress").dataset.used = "0";
    toast(errorText(err), "error");
  }
}

function showProgress(p) {
  const known = p.total > 0;
  const fill = $("bar-fill");
  fill.classList.toggle("pulse", !known);
  if (known) fill.style.width = p.percent + "%";

  $("percent").textContent = known ? p.percent.toFixed(1) + "%" : "";
  const stageKey = "st_" + p.stage.replace(/\s+/g, "_");
  $("stage").textContent = STRINGS.en[stageKey] ? t(stageKey) : p.stage;
  $("sizes").textContent = known ? `${formatBytes(p.done)} / ${formatBytes(p.total)}` : "";

  const now = performance.now();
  if (known && state.lastTick && p.done >= state.lastBytes) {
    const rate = ((p.done - state.lastBytes) / (now - state.lastTick)) * 1000;
    state.speed = state.speed ? state.speed * 0.8 + rate * 0.2 : rate;
  }
  state.lastBytes = p.done;
  state.lastTick = now;
  $("speed").textContent = state.speed > 0 ? formatBytes(state.speed) + "/s" : "";
}

function appendLog(line) {
  const log = $("log");
  log.textContent += line + "\n";
  if (log.textContent.length > 20000) log.textContent = log.textContent.slice(-12000);
  log.scrollTop = log.scrollHeight;
}

function downloadFinished(result) {
  setBusy(false);
  $("acc-pass").value = "";
  $("acc-guard").value = "";

  if (result.ok) {
    $("bar-fill").classList.remove("pulse");
    $("bar-fill").style.width = "100%";
    $("percent").textContent = "100%";
    toast(t("t_done"), "ok");
    loadLibrary();
  } else if (result.code === "cancelled") {
    toast(t("t_cancelled"));
  } else {
    toast(errorText(result.code), "error");
  }
}

/* ---------- library ---------- */

async function loadLibrary() {
  const games = await invoke("get_library");
  $("library-count").textContent = games.length;
  $("library-empty").classList.toggle("hidden", games.length > 0);

  const grid = $("library");
  grid.replaceChildren();
  for (const game of games) {
    const date = new Date(game.installedAt * 1000).toLocaleDateString(LOCALES[state.lang]);
    grid.append(
      el("div", { class: "card" },
        el("img", { src: game.image, alt: "" }),
        el("div", { class: "card-body" },
          el("strong", { title: game.name }, game.name),
          el("span", { class: "muted small" }, `${formatBytes(game.size)} · ${t("lib_installed")} ${date}`),
          el("div", { class: "card-actions" },
            el("button", { class: "primary", onclick: () => openPlay(game) }, t("lib_play")),
            el("button", { class: "ghost", onclick: () => invoke("open_target", { target: game.dir }) }, t("lib_folder")),
            el("button", { class: "ghost", onclick: () => confirmRemove(game) }, t("lib_remove"))
          )
        )
      )
    );
  }
}

/* ---------- modal ---------- */

function closeModal() {
  $("modal").classList.add("hidden");
  $("modal-card").replaceChildren();
}

function openModal(...nodes) {
  $("modal-card").replaceChildren(...nodes);
  $("modal").classList.remove("hidden");
}

const warnIcon = () => {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  for (const d of ["M12 3l9 16H3z", "M12 10v4m0 3h.01"]) {
    const path = document.createElementNS(ns, "path");
    path.setAttribute("d", d);
    svg.append(path);
  }
  return svg;
};

async function openPlay(game) {
  const exes = await invoke("find_executables", { dir: game.dir });

  const agree = el("input", { type: "checkbox" });
  const launchBtn = el("button", { class: "primary", disabled: "" }, t("warn_launch"));
  const select = el("select");
  exes.forEach((exe) => select.append(el("option", { value: exe.path }, `${exe.name}  (${formatBytes(exe.size)})`)));

  const refresh = () => {
    launchBtn.disabled = !(agree.checked && exes.length);
  };
  agree.addEventListener("change", refresh);

  launchBtn.addEventListener("click", async () => {
    try {
      await invoke("launch", { path: select.value });
      closeModal();
    } catch (err) {
      toast(errorText(err), "error");
    }
  });

  const exeBlock = exes.length
    ? el("label", {}, el("span", { class: "muted small" }, t("warn_exe")), select)
    : el("p", { class: "muted" }, t("warn_none"));

  openModal(
    el("h3", {}, warnIcon(), t("warn_title")),
    el("p", { class: "note" }, t("warn_body")),
    exeBlock,
    el("label", { class: "check" }, agree, el("span", {}, t("warn_check"))),
    el("div", { class: "foot" },
      el("button", { class: "ghost", onclick: closeModal }, t("common_cancel")),
      launchBtn
    )
  );
}

function confirmRemove(game) {
  const wipe = el("input", { type: "checkbox" });
  openModal(
    el("h3", {}, t("rm_title")),
    el("p", { class: "muted" }, `${game.name} — ${t("rm_body")}`),
    el("label", { class: "check" }, wipe, el("span", {}, t("rm_files"))),
    el("div", { class: "foot" },
      el("button", { class: "ghost", onclick: closeModal }, t("common_cancel")),
      el("button", {
        class: "danger",
        onclick: async () => {
          try {
            await invoke("remove_game", { appId: game.appId, deleteFiles: wipe.checked });
            toast(t("t_removed"));
            loadLibrary();
          } catch (err) {
            toast(String(err), "error");
          }
          closeModal();
        },
      }, t("rm_confirm"))
    )
  );
}

/* ---------- settings ---------- */

async function chooseFolder() {
  const picked = await invoke("pick_folder");
  if (!picked) return;
  state.installDir = picked;
  $("install-dir").value = picked;
  await invoke("set_settings", { settings: { lang: state.lang, installDir: picked } });
  toast(t("t_dir_saved"), "ok");
}

/* ---------- wiring ---------- */

function bind() {
  document.querySelectorAll(".nav-item").forEach((b) => b.addEventListener("click", () => showView(b.dataset.view)));
  document.querySelectorAll("[data-lang]").forEach((b) => b.addEventListener("click", () => setLanguage(b.dataset.lang)));

  $("theme-toggle").addEventListener("click", () => {
    applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
  });

  $("lookup").addEventListener("submit", (e) => {
    e.preventDefault();
    lookup();
  });

  $("paste").addEventListener("click", async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) return toast(t("t_pasted_empty"));
      $("query").value = text.trim();
      lookup();
    } catch (_) {
      $("query").focus();
    }
  });

  $("store-link").addEventListener("click", () => {
    if (state.info) invoke("open_target", { target: `https://store.steampowered.com/app/${state.info.appId}` });
  });

  $("start").addEventListener("click", startDownload);
  $("cancel").addEventListener("click", () => invoke("cancel_download"));

  $("browse").addEventListener("click", chooseFolder);
  $("open-dir").addEventListener("click", () => invoke("open_target", { target: state.installDir }));

  $("modal").addEventListener("mousedown", (e) => {
    if (e.target === $("modal")) closeModal();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeModal();
  });
}

async function init() {
  applyTheme(localStorage.getItem("sd.theme") || "dark");
  bind();

  const settings = await invoke("get_settings");
  state.installDir = settings.installDir;
  $("install-dir").value = settings.installDir;

  // first launch: follow the system language when we support it
  const saved = localStorage.getItem("sd.lang");
  const system = (navigator.language || "en").slice(0, 2);
  state.lang = saved || (STRINGS[system] ? system : settings.lang || "en");

  applyLanguage();

  await listen("download-progress", (e) => showProgress(e.payload));
  await listen("download-log", (e) => appendLog(e.payload));
  await listen("download-done", (e) => downloadFinished(e.payload));
}

init();
