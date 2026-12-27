function invoke(cmd, args = {}) {
  return window.__TAURI_INTERNALS__.invoke(cmd, args);
}

function listen(event, handler) {
  const cbId = window.__TAURI_INTERNALS__.transformCallback(handler, false);
  return invoke("plugin:event|listen", {
    event,
    target: { kind: "Any" },
    handler: cbId,
  });
}

function normKey(p) {
  return String(p || "").replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function esc(s) {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function fmtRam(mb) {
  const n = Number(mb) || 0;
  return `${(n / 1024).toFixed(n % 1024 === 0 ? 0 : 1)} GB`;
}

function shortVer(ver) {
  const s = String(ver || "?");
  return s.length > 6 ? s.slice(0, 6) : s;
}

// State
const state = {
  view: "instances",
  instances: [],
  selectedPath: localStorage.getItem("ika_selected_instance") || "",
  running: new Set(),
  statusByInstance: new Map(),
  mods: [],
  modsLoadedFor: "",
  javaList: null,
  liveLogs: [],
  selectedLogFile: "__live__",
  searchInstances: "",
  sourceFilter: "all",
  loaderFilter: "all",
  searchMods: "",
  auth: {
    client_id: "",
    client_id_configured: false,
    client_id_embedded: false,
    account: null,
    storage_encrypted: true,
  },
  mcVersions: null,
  mcVersionsSnapshots: false,
  devicePollTimer: null,
  activeDevice: null,
  instancesLoaded: false,
};

const el = (id) => document.getElementById(id);

let toastTimer = null;
function toast(msg) {
  const t = el("toast");
  t.textContent = msg;
  t.classList.remove("hidden");
  t.style.animation = "none";
  void t.offsetWidth;
  t.style.animation = "";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.add("hidden"), 3800);
}

function getSelected() {
  return state.instances.find((i) => i.path === state.selectedPath) || null;
}

function setStatus(instPath, text, kind = "") {
  state.statusByInstance.set(normKey(instPath), { text, kind });
  const sel = getSelected();
  if (sel && normKey(sel.path) === normKey(instPath)) {
    const box = el("hero-status-box");
    if (box) {
      box.textContent = text;
      box.className = "hero-status" + (kind ? ` is-${kind}` : "");
    }
    const dot = el("hero-status-dot");
    if (dot) {
      dot.className = "sonar-dot" + (kind === "error" ? " is-error" : "");
    }
  }
}

// =========================================================================
// PRE-LAUNCHER AUTH GATE & STEPPER
// =========================================================================

function resetStepper(show = false) {
  const stepper = el("gate-stepper");
  stepper.classList.toggle("hidden", !show);
  stepper.querySelectorAll(".step-item").forEach((s) => {
    s.classList.remove("is-active", "is-done", "is-error");
  });
}

function updateStepper(step, status) {
  const stepper = el("gate-stepper");
  stepper.classList.remove("hidden");
  const item = stepper.querySelector(`[data-step="${step}"]`);
  if (!item) return;
  item.classList.remove("is-active", "is-done", "is-error");
  if (status === "active") item.classList.add("is-active");
  else if (status === "done") item.classList.add("is-done");
  else if (status === "error") item.classList.add("is-error");
}

function hideGateError() {
  el("gate-error-card").classList.add("hidden");
}

function showGateError(err, secondaryAction = null) {
  const card = el("gate-error-card");
  const title = el("gate-error-title");
  const code = el("gate-error-code");
  const msg = el("gate-error-msg");
  const act1 = el("gate-error-action");
  const act2 = el("gate-error-action2");

  const obj =
    err && typeof err === "object" && err.title
      ? err
      : {
          code: "AUTH_ERROR",
          title: "Error de autenticación",
          message: String(err || "No se pudo completar el inicio de sesión."),
          action_label: null,
          action_url: null,
        };

  title.textContent = obj.title;
  code.textContent = obj.code || "ERROR";
  msg.textContent = obj.message;

  if (obj.action_label && obj.action_url) {
    act1.textContent = obj.action_label;
    act1.onclick = () => invoke("open_path", { path: obj.action_url }).catch(() => {});
    act1.classList.remove("hidden");
  } else {
    act1.classList.add("hidden");
  }

  if (secondaryAction && secondaryAction.label && secondaryAction.url) {
    act2.textContent = secondaryAction.label;
    act2.onclick = () => invoke("open_path", { path: secondaryAction.url }).catch(() => {});
    act2.classList.remove("hidden");
  } else {
    act2.classList.add("hidden");
  }

  card.classList.remove("hidden");
  card.style.animation = "none";
  void card.offsetWidth;
  card.style.animation = "";
}

function renderGateState() {
  const acc = state.auth.account;
  const gate = el("auth-gate");
  const shell = el("app-shell");
  const dot = el("account-dot");
  const btn = el("btn-account");
  const initials = el("account-initials");
  const accountLabel = el("account-label");
  const details = el("gate-client-id-details");

  details.classList.toggle("hidden", !!state.auth.client_id_embedded);
  el("gate-input-client-id").value = state.auth.client_id || "";
  const badge = el("gate-client-id-badge");
  if (state.auth.client_id_configured) {
    badge.textContent = "Configurado";
    badge.className = "badge badge-running";
  } else {
    badge.textContent = "Sin configurar";
    badge.className = "badge";
    if (!state.auth.client_id_embedded) details.open = true;
  }

  if (acc && acc.owns_minecraft) {
    gate.classList.add("hidden");
    shell.classList.remove("hidden");
    dot.className = "account-dot is-ok";
    btn.title = `${acc.username} (Licencia verificada)`;
    initials.textContent = acc.username.slice(0, 2).toUpperCase();
    if (accountLabel) accountLabel.textContent = acc.username;
    el("signed-in-username").textContent = acc.username;
    el("signed-in-uuid").textContent = `UUID: ${acc.uuid}`;
    if (!state.instancesLoaded) {
      state.instancesLoaded = true;
      loadInstances();
    }
  } else {
    shell.classList.add("hidden");
    gate.classList.remove("hidden");
  }
  document.body.classList.add("app-ready");
}

async function initAuthGate() {
  try {
    state.auth = await invoke("get_auth_state");
  } catch {
    state.auth = {
      client_id: "",
      client_id_configured: false,
      client_id_embedded: false,
      account: null,
    };
  }

  if (state.auth.account) {
    const nowSec = Math.floor(Date.now() / 1000);
    if (nowSec + 300 >= (state.auth.account.expires_at_unix || 0)) {
      try {
        state.auth.account = await invoke("msa_refresh_session");
      } catch (err) {
        await invoke("msa_logout").catch(() => {});
        state.auth.account = null;
        renderGateState();
        showGateError(err);
        return;
      }
    }
  }
  renderGateState();
}

function stopDevicePolling() {
  if (state.devicePollTimer) {
    clearTimeout(state.devicePollTimer);
    state.devicePollTimer = null;
  }
  state.activeDevice = null;
  el("gate-device-box").classList.add("hidden");
}

function scheduleDevicePoll(intervalSec) {
  state.devicePollTimer = setTimeout(async () => {
    if (!state.activeDevice) return;
    try {
      const res = await invoke("msa_poll_device_code", {
        deviceCode: state.activeDevice.device_code,
      });
      if (!state.activeDevice) return;
      if (res.status === "pending") {
        scheduleDevicePoll(intervalSec);
      } else if (res.status === "slow_down") {
        scheduleDevicePoll(intervalSec + 5);
      } else if (res.status === "authorized" && res.account) {
        stopDevicePolling();
        hideGateError();
        state.auth.account = res.account;
        toast(`Sesión verificada: ${res.account.username}`);
        renderGateState();
      } else {
        stopDevicePolling();
        showGateError(res.error || "La autorización no se completó.");
      }
    } catch (err) {
      stopDevicePolling();
      showGateError(err);
    }
  }, intervalSec * 1000);
}

// =========================================================================
// VIEWS
// =========================================================================

function switchView(view) {
  state.view = view;
  document.querySelectorAll("#nav-tabs .nav-tab").forEach((b) => {
    b.classList.toggle("active", b.dataset.view === view);
  });
  document.querySelectorAll(".view").forEach((v) => {
    v.classList.toggle("active", v.id === `view-${view}`);
  });
  if (view === "mods") {
    const sel = getSelected();
    if (sel && state.modsLoadedFor !== sel.path) loadMods(sel);
    else renderMods();
  } else if (view === "console") {
    refreshLogFiles();
    renderConsole();
  }
}

// =========================================================================
// INSTANCES: HERO + UNSQUISHABLE CARD GRID
// =========================================================================

async function loadInstances(selectPath = null) {
  const listEl = el("instances-list");
  if (state.instances.length === 0) {
    listEl.innerHTML = `<div class="empty">Cargando instancias...</div>`;
  }
  try {
    const [insts, running] = await Promise.all([
      invoke("get_all_instances"),
      invoke("get_running_instances").catch(() => []),
    ]);
    state.instances = Array.isArray(insts) ? insts : [];
    state.running = new Set((running || []).map(normKey));

    if (selectPath && state.instances.some((i) => i.path === selectPath)) {
      state.selectedPath = selectPath;
    } else if (!state.instances.some((i) => i.path === state.selectedPath)) {
      state.selectedPath = state.instances[0]?.path || "";
    }
    if (state.selectedPath) {
      localStorage.setItem("ika_selected_instance", state.selectedPath);
    }
    renderHero(true);
    renderInstances();
  } catch (err) {
    listEl.innerHTML = `<div class="empty">Error cargando instancias: ${esc(err)}</div>`;
  }
}

function filteredInstances() {
  const q = state.searchInstances.trim().toLowerCase();
  return state.instances.filter((i) => {
    if (state.sourceFilter !== "all" && i.source !== state.sourceFilter) return false;
    if (state.loaderFilter !== "all" && String(i.loader).toLowerCase() !== state.loaderFilter.toLowerCase()) return false;
    if (q) {
      const hay = `${i.name} ${i.mc_version} ${i.loader} ${i.source}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
}

function renderHero(animate = false) {
  const hero = el("instance-hero");
  const inst = getSelected();
  if (!inst) {
    hero.className = "play-stage hero-vanilla";
    hero.innerHTML = `<div class="empty" style="padding:18px 0;">Crea o selecciona una instancia abajo para empezar.</div>`;
    return;
  }

  const loaderKey = String(inst.loader || "vanilla").toLowerCase();
  const running = state.running.has(normKey(inst.path));
  const st = state.statusByInstance.get(normKey(inst.path)) || {
    text: running ? "Juego en ejecución" : "Listo para jugar",
    kind: running ? "running" : "",
  };

  hero.className = `play-stage hero-${loaderKey}`;
  hero.innerHTML = `
    <div class="hud-corners" aria-hidden="true"></div>

    <div class="stage-top-meta">
      <span class="badge badge-accent">MC ${esc(inst.mc_version)}</span>
      <span class="badge badge-indigo">${esc(inst.loader)}${inst.loader_version ? ` ${esc(inst.loader_version)}` : ""}</span>
      <button type="button" class="badge badge-click" id="hero-go-mods" title="Abrir gestor de mods">${inst.mod_count} mods →</button>
      <span class="badge">${fmtRam(inst.max_mem_mb)} RAM</span>
      <span class="badge">${esc(inst.source)}</span>
      ${running ? `<span class="badge badge-running">● En ejecución</span>` : ""}
    </div>

    <h1 class="hero-title" title="${esc(inst.name)}">${esc(inst.name)}</h1>

    <button type="button" id="btn-play-stop" class="hero-play-btn ${running ? "btn-danger" : "btn-play"}">
      <span class="play-core">
        ${
          running
            ? `<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2.5"/></svg>`
            : `<svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" style="margin-left:2px;"><polygon points="6 4 20 12 6 20 6 4"/></svg>`
        }
      </span>
      <span class="play-text-stack">
        <span class="play-label-main">${running ? "DETENER" : "JUGAR"}</span>
        <span class="play-label-sub">${running ? "CERRAR PROCESO" : "INICIAR MINECRAFT"}</span>
      </span>
    </button>

    <div class="hero-status-row">
      <span id="hero-status-dot" class="sonar-dot ${st.kind === "error" ? "is-error" : ""}"></span>
      <div id="hero-status-box" class="hero-status ${st.kind ? `is-${st.kind}` : ""}" title="${esc(st.text)}">${esc(st.text)}</div>
    </div>

    <div class="hero-actions">
      <button type="button" id="btn-inst-settings" class="btn btn-sm btn-icon-label">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.604.852.997 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>
        <span>Ajustes</span>
      </button>
      <button type="button" id="btn-inst-mods" class="btn btn-sm btn-icon-label">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/></svg>
        <span>Mods</span>
      </button>
      <button type="button" id="btn-inst-folder" class="btn btn-sm btn-icon-label">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
        <span>Carpeta</span>
      </button>
      <button type="button" id="btn-inst-rename" class="btn btn-sm">Renombrar</button>
      <button type="button" id="btn-inst-duplicate" class="btn btn-sm">Duplicar</button>
      <button type="button" id="btn-inst-delete" class="btn btn-sm btn-danger-outline">Eliminar</button>
    </div>
  `;

  if (animate) {
    hero.classList.remove("is-anim");
    void hero.offsetWidth;
    hero.classList.add("is-anim");
  }

  el("hero-go-mods").addEventListener("click", () => switchView("mods"));
  el("btn-inst-mods").addEventListener("click", () => switchView("mods"));
  el("btn-play-stop").addEventListener("click", () => (running ? stopGame(inst) : launchGame(inst)));
  el("btn-inst-settings").addEventListener("click", () => openSettings(inst));
  el("btn-inst-folder").addEventListener("click", () => invoke("open_path", { path: inst.mc_dir }).catch((e) => toast(`Error: ${e}`)));
  el("btn-inst-rename").addEventListener("click", async () => {
    const newName = prompt("Nuevo nombre para la instancia:", inst.name);
    if (!newName || !newName.trim()) return;
    try {
      await invoke("rename_instance", { instancePath: inst.path, newName: newName.trim() });
      toast("Instancia renombrada");
      await loadInstances(inst.path);
    } catch (e) {
      toast(`Error: ${e}`);
    }
  });
  el("btn-inst-duplicate").addEventListener("click", async () => {
    toast("Duplicando instancia...");
    try {
      const newPath = await invoke("duplicate_instance", { instancePath: inst.path });
      toast("Instancia duplicada");
      await loadInstances(newPath);
    } catch (e) {
      toast(`Error: ${e}`);
    }
  });
  el("btn-inst-delete").addEventListener("click", async () => {
    if (!confirm(`¿Mover "${inst.name}" a la papelera de IkaLauncher?`)) return;
    try {
      await invoke("trash_instance", { instancePath: inst.path });
      toast("Instancia movida a papelera");
      await loadInstances();
    } catch (e) {
      toast(`Error: ${e}`);
    }
  });
}

function renderInstances() {
  const items = filteredInstances();
  el("instances-count").textContent = `${items.length} / ${state.instances.length}`;
  const listEl = el("instances-list");
  if (items.length === 0) {
    listEl.innerHTML = `<div class="empty">No hay instancias que coincidan con los filtros.</div>`;
    return;
  }
  listEl.innerHTML = items
    .map((inst, idx) => {
      const selected = inst.path === state.selectedPath ? "selected" : "";
      const running = state.running.has(normKey(inst.path));
      const loaderCls = `loader-${String(inst.loader || "vanilla").toLowerCase()}`;
      return `
        <div class="inst-card ${loaderCls} ${selected}" role="button" tabindex="0" style="--i:${idx}" data-path="${esc(inst.path)}">
          <div class="inst-card-top">
            <div class="inst-emblem">${esc(shortVer(inst.mc_version))}</div>
            <div class="inst-info">
              <div class="inst-card-title" title="${esc(inst.name)}">${esc(inst.name)}</div>
              <div class="inst-card-sub">
                <span>${esc(inst.loader)}</span>
                <span>·</span>
                <span>${esc(inst.source)}</span>
              </div>
            </div>
            <button type="button" class="card-quick-play" data-quick-play="${esc(inst.path)}" title="Jugar ahora">
              <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg>
            </button>
          </div>
          <div class="inst-card-meta">
            <span class="badge badge-accent">${esc(inst.mc_version)}</span>
            <span class="badge">${inst.mod_count} mods</span>
            <span class="badge">${fmtRam(inst.max_mem_mb)}</span>
            ${running ? `<span class="badge badge-running">● En vivo</span>` : ""}
          </div>
        </div>`;
    })
    .join("");

  const selectCard = (path) => {
    const viewInst = el("view-instances");
    if (viewInst && viewInst.classList.contains("dock-expanded")) {
      viewInst.classList.remove("dock-expanded");
      const toggleBtn = el("btn-toggle-dock");
      if (toggleBtn) toggleBtn.textContent = "Expandir lista ↑";
    }
    if (state.selectedPath === path) return;
    state.selectedPath = path;
    state.modsLoadedFor = "";
    localStorage.setItem("ika_selected_instance", state.selectedPath);
    listEl.querySelectorAll(".inst-card").forEach((c) => {
      c.classList.toggle("selected", c.dataset.path === state.selectedPath);
    });
    renderHero(true);
  };

  listEl.querySelectorAll(".inst-card").forEach((card) => {
    card.addEventListener("click", () => selectCard(card.dataset.path));
    card.addEventListener("dblclick", () => {
      const targetPath = card.dataset.path;
      selectCard(targetPath);
      const target = state.instances.find((i) => i.path === targetPath);
      if (target) launchGame(target);
    });
    card.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        selectCard(card.dataset.path);
      }
    });
  });

  listEl.querySelectorAll("[data-quick-play]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const targetPath = btn.dataset.quickPlay;
      selectCard(targetPath);
      const target = state.instances.find((i) => i.path === targetPath);
      if (target) launchGame(target);
    });
  });
}

async function launchGame(inst) {
  const btn = el("btn-play-stop");
  if (btn) btn.disabled = true;
  setStatus(inst.path, "Preparando lanzamiento...", "");
  appendLiveLog("SYS", `--- Iniciando ${inst.name} (${inst.mc_version} ${inst.loader}) ---`);

  try {
    const msg = await invoke("launch_game", { instancePath: inst.path });
    state.running.add(normKey(inst.path));
    setStatus(inst.path, msg, "running");
    toast(msg);
  } catch (e) {
    setStatus(inst.path, `Error: ${e}`, "error");
    appendLiveLog("ERROR", String(e));
    toast(`No se pudo iniciar: ${e}`);
  } finally {
    renderHero(false);
    renderInstances();
  }
}

async function stopGame(inst) {
  try {
    await invoke("stop_game", { instancePath: inst.path });
    state.running.delete(normKey(inst.path));
    setStatus(inst.path, "Detenido", "");
    toast("Juego detenido");
    renderHero(false);
    renderInstances();
  } catch (e) {
    toast(`Error: ${e}`);
  }
}

// =========================================================================
// CREATE INSTANCE (LIVE MOJANG + LOADER VERSIONS + RAM SLIDER)
// =========================================================================

function syncRamPair(rangeId, numId, labelId) {
  const range = el(rangeId);
  const num = el(numId);
  const label = el(labelId);
  const updateLabel = (val) => {
    const mb = parseInt(val, 10) || 512;
    label.textContent = `${fmtRam(mb)} (${mb} MB)`;
  };
  range.addEventListener("input", () => {
    num.value = range.value;
    updateLabel(range.value);
  });
  num.addEventListener("input", () => {
    const v = Math.max(512, Math.min(65536, parseInt(num.value, 10) || 4096));
    range.value = Math.min(16384, Math.max(1024, v));
    updateLabel(v);
  });
  updateLabel(num.value);
}

async function populateMcVersions(force = false) {
  const includeSnapshots = el("create-snapshots").checked;
  const statusEl = el("create-mc-status");
  if (force || !state.mcVersions || state.mcVersionsSnapshots !== includeSnapshots) {
    statusEl.textContent = "Cargando versiones de Mojang...";
    el("btn-submit-create").disabled = true;
    try {
      state.mcVersions = await invoke("fetch_mc_versions", { includeSnapshots });
      state.mcVersionsSnapshots = includeSnapshots;
      statusEl.textContent = `${state.mcVersions.length} versiones disponibles`;
    } catch (err) {
      state.mcVersions = [];
      statusEl.textContent = `No se pudieron cargar versiones: ${err}`;
    } finally {
      el("btn-submit-create").disabled = false;
    }
  }
  renderMcVersionOptions();
}

function renderMcVersionOptions() {
  const sel = el("create-mc");
  const prev = sel.value;
  const filter = el("create-mc-filter").value.trim().toLowerCase();
  const list = (state.mcVersions || []).filter((v) => !filter || v.id.toLowerCase().includes(filter));
  sel.innerHTML = list
    .map((v) => `<option value="${esc(v.id)}">${esc(v.id)}${v.version_type === "snapshot" ? " (snapshot)" : ""}</option>`)
    .join("");
  if (prev && list.some((v) => v.id === prev)) sel.value = prev;
  else if (list.some((v) => v.id === "1.21.1")) sel.value = "1.21.1";
  populateLoaderVersions();
}

async function populateLoaderVersions() {
  const loader = el("create-loader").value;
  const mcVersion = el("create-mc").value;
  const sel = el("create-loader-ver");
  if (loader === "Vanilla" || !mcVersion) {
    sel.disabled = true;
    sel.innerHTML = `<option value="">No aplica (Vanilla)</option>`;
    return;
  }
  sel.disabled = true;
  sel.innerHTML = `<option value="">Cargando ${esc(loader)}...</option>`;
  el("btn-submit-create").disabled = true;
  try {
    const versions = await invoke("fetch_loader_versions", { mcVersion, loader });
    if (!versions || versions.length === 0) {
      sel.innerHTML = `<option value="">Sin versiones para ${esc(mcVersion)}</option>`;
      return;
    }
    sel.innerHTML = versions
      .map((v) => `<option value="${esc(v.version)}">${esc(v.version)}${v.recommended ? " (recomendada)" : ""}</option>`)
      .join("");
    sel.disabled = false;
  } catch (err) {
    sel.innerHTML = `<option value="">Error cargando loader</option>`;
    el("create-mc-status").textContent = String(err);
  } finally {
    el("btn-submit-create").disabled = false;
  }
}

// =========================================================================
// MODS
// =========================================================================

async function loadMods(inst) {
  el("mods-instance-label").textContent = inst.name;
  el("mods-list").innerHTML = `<div class="empty">Cargando mods...</div>`;
  try {
    state.mods = await invoke("list_instance_mods", { modsPath: inst.mods_path });
    state.modsLoadedFor = inst.path;
    renderMods();
  } catch (e) {
    el("mods-list").innerHTML = `<div class="empty">Error: ${esc(e)}</div>`;
  }
}

function updateModsCounter() {
  const activeCount = state.mods.filter((m) => !m.is_disabled).length;
  el("mods-count").textContent = `${activeCount} activos / ${state.mods.length}`;
}

function renderMods() {
  const inst = getSelected();
  const listEl = el("mods-list");
  if (!inst) {
    el("mods-instance-label").textContent = "Sin instancia seleccionada";
    el("mods-count").textContent = "";
    listEl.innerHTML = `<div class="empty">Selecciona una instancia para ver sus mods.</div>`;
    return;
  }
  el("mods-instance-label").textContent = `${inst.name} · ${inst.mc_version} ${inst.loader}`;
  const q = state.searchMods.trim().toLowerCase();
  const filtered = state.mods.filter((m) => !q || `${m.display_name} ${m.filename}`.toLowerCase().includes(q));
  updateModsCounter();

  if (filtered.length === 0) {
    listEl.innerHTML = `<div class="empty">No hay mods para mostrar.</div>`;
    return;
  }

  listEl.innerHTML = filtered
    .map(
      (m, idx) => `
      <div class="mod-row ${m.is_disabled ? "disabled" : ""}" style="--i:${idx}" data-row="${esc(m.filepath)}">
        <button class="switch-btn ${m.is_disabled ? "" : "is-on"}" data-toggle="${esc(m.filepath)}" aria-pressed="${!m.is_disabled}" title="${m.is_disabled ? "Activar mod" : "Desactivar mod"}">
          <span class="switch-track"><span class="switch-thumb"></span></span>
        </button>
        <div style="min-width:0;">
          <div class="mod-name">${esc(m.display_name)}${m.version ? ` <span class="muted">v${esc(m.version)}</span>` : ""}</div>
          <div class="mod-sub">${esc(m.filename)}</div>
        </div>
        <div class="muted" style="text-align:right;">${esc(m.size_str)}</div>
        <button class="btn btn-sm btn-danger-outline" data-del="${esc(m.filepath)}">Borrar</button>
      </div>`
    )
    .join("");

  listEl.querySelectorAll("[data-toggle]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const oldPath = btn.dataset.toggle;
      try {
        const updated = await invoke("toggle_mod_disabled", { filePath: oldPath });
        const idx = state.mods.findIndex((m) => m.filepath === oldPath);
        if (idx !== -1) state.mods[idx] = updated;
        btn.dataset.toggle = updated.filepath;
        btn.classList.toggle("is-on", !updated.is_disabled);
        btn.setAttribute("aria-pressed", String(!updated.is_disabled));
        const row = btn.closest(".mod-row");
        if (row) {
          row.classList.toggle("disabled", updated.is_disabled);
          const delBtn = row.querySelector("[data-del]");
          if (delBtn) delBtn.dataset.del = updated.filepath;
          const sub = row.querySelector(".mod-sub");
          if (sub) sub.textContent = updated.filename;
        }
        updateModsCounter();
      } catch (e) {
        toast(`Error: ${e}`);
      }
    });
  });

  listEl.querySelectorAll("[data-del]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (!confirm("¿Eliminar este archivo de mod del disco?")) return;
      try {
        await invoke("delete_mod_file", { filePath: btn.dataset.del });
        state.mods = state.mods.filter((m) => m.filepath !== btn.dataset.del);
        renderMods();
        toast("Mod eliminado");
      } catch (e) {
        toast(`Error: ${e}`);
      }
    });
  });
}

// =========================================================================
// CONSOLE
// =========================================================================

function appendLiveLog(level, text) {
  state.liveLogs.push({ level, text });
  if (state.liveLogs.length > 2000) state.liveLogs.splice(0, state.liveLogs.length - 2000);
  if (state.view === "console" && state.selectedLogFile === "__live__") {
    const out = el("console-output");
    const span = document.createElement("span");
    if (level === "ERROR") span.className = "log-error";
    else if (level === "WARN") span.className = "log-warn";
    else if (level === "SYS") span.className = "log-sys";
    span.textContent = text + "\n";
    out.appendChild(span);
    if (el("chk-autoscroll").checked) out.scrollTop = out.scrollHeight;
  }
}

function renderConsole() {
  const out = el("console-output");
  if (state.selectedLogFile === "__live__") {
    out.innerHTML = state.liveLogs
      .map((l) => {
        const cls =
          l.level === "ERROR"
            ? "log-error"
            : l.level === "WARN"
            ? "log-warn"
            : l.level === "SYS"
            ? "log-sys"
            : "";
        return `<span class="${cls}">${esc(l.text)}\n</span>`;
      })
      .join("");
    if (el("chk-autoscroll").checked) out.scrollTop = out.scrollHeight;
  }
}

async function refreshLogFiles() {
  const sel = el("select-log-file");
  const inst = getSelected();
  const prev = sel.value;
  sel.innerHTML = `<option value="__live__">En vivo</option>`;
  if (!inst) return;
  try {
    const files = await invoke("list_instance_logs", { instancePath: inst.path });
    for (const f of files) {
      const opt = document.createElement("option");
      opt.value = f.path;
      opt.textContent = `${f.kind === "crash" ? "[CRASH] " : ""}${f.name}`;
      sel.appendChild(opt);
    }
    if ([...sel.options].some((o) => o.value === prev)) sel.value = prev;
    else {
      sel.value = "__live__";
      state.selectedLogFile = "__live__";
    }
  } catch {
    // ignore
  }
}

// =========================================================================
// MODALS & LEGAL
// =========================================================================

function closeModal(id) {
  el(id).classList.add("hidden");
}

function anyModalOpen() {
  return [...document.querySelectorAll(".modal-backdrop")].some(
    (m) => !m.classList.contains("hidden")
  );
}

function openLegalModal(kind) {
  const title = el("legal-modal-title");
  const body = el("legal-modal-body");
  if (kind === "privacy") {
    title.textContent = "Política de Privacidad — Ika Launcher";
    body.innerHTML = `
      <p>Ika Launcher solicita únicamente los permisos mínimos de OAuth 2.0 necesarios para verificar tu cuenta de Minecraft: Java Edition:</p>
      <ul>
        <li><strong>XboxLive.signin</strong>: autenticar con Xbox Live y Minecraft Services.</li>
        <li><strong>offline_access</strong>: mantener tu sesión activa mediante refresh token.</li>
      </ul>
      <h3>Almacenamiento local cifrado</h3>
      <p>Los tokens se guardan exclusivamente en tu equipo en <code>%APPDATA%\\IkaLauncher\\auth_session.dpapi</code>, cifrados con <strong>Windows DPAPI</strong>. No existen servidores propios, ni telemetría, ni analíticas, ni anuncios.</p>
      <h3>Eliminación</h3>
      <p>Al pulsar <strong>Cerrar sesión</strong>, el archivo de sesión cifrado se elimina inmediatamente de tu equipo.</p>`;
  } else {
    title.textContent = "Términos de Servicio — Ika Launcher";
    body.innerHTML = `
      <ul>
        <li>Debes poseer una licencia legítima de <strong>Minecraft: Java Edition</strong> vinculada a tu cuenta de Microsoft.</li>
        <li>Ika Launcher exige verificación obligatoria de licencia (<code>entitlements/mcstore</code>) antes de permitir el acceso al launcher o iniciar el juego.</li>
        <li>El uso de Minecraft se rige por el <strong>Minecraft EULA</strong> y el <strong>Microsoft Services Agreement</strong>.</li>
        <li>Ika Launcher es un proyecto independiente bajo licencia MIT. <strong>No es un producto oficial de Minecraft ni está aprobado o asociado con Mojang o Microsoft.</strong></li>
      </ul>`;
  }
  el("modal-legal").classList.remove("hidden");
}

async function ensureJavaList() {
  if (state.javaList !== null) return state.javaList;
  try {
    state.javaList = await invoke("list_java_installations");
  } catch {
    state.javaList = [];
  }
  return state.javaList;
}

function populateJavaSelect(selectedPath) {
  const sel = el("settings-java");
  const list = state.javaList || [];
  sel.innerHTML = `<option value="">Automático</option>`;
  let found = false;
  for (const j of list) {
    const opt = document.createElement("option");
    opt.value = j.path;
    opt.textContent = `Java ${j.major} (${j.vendor} ${j.version})`;
    if (selectedPath && j.path.toLowerCase() === selectedPath.toLowerCase()) {
      opt.selected = true;
      found = true;
    }
    sel.appendChild(opt);
  }
  if (selectedPath && !found) {
    const opt = document.createElement("option");
    opt.value = selectedPath;
    opt.textContent = selectedPath;
    opt.selected = true;
    sel.appendChild(opt);
  }
}

async function openSettings(inst) {
  el("settings-name").value = inst.name;
  el("settings-ram").value = inst.max_mem_mb;
  el("settings-ram-range").value = Math.min(16384, Math.max(1024, inst.max_mem_mb));
  el("settings-ram-label").textContent = `${fmtRam(inst.max_mem_mb)} (${inst.max_mem_mb} MB)`;
  el("settings-jvm").value = inst.jvm_args || "";
  el("modal-settings").classList.remove("hidden");
  await ensureJavaList();
  populateJavaSelect(inst.java_path || "");
}

function openCreateModal() {
  el("form-create").reset();
  el("create-ram").value = "4096";
  el("create-ram-range").value = "4096";
  el("create-ram-label").textContent = "4 GB (4096 MB)";
  el("create-loader").value = "Vanilla";
  document.querySelectorAll("#create-loader-pills .loader-pill").forEach((p) => {
    p.classList.toggle("active", p.dataset.loader === "Vanilla");
  });
  el("modal-create").classList.remove("hidden");
  populateMcVersions(false);
}

// =========================================================================
// EVENTS & SHORTCUTS
// =========================================================================

function bindEvents() {
  syncRamPair("create-ram-range", "create-ram", "create-ram-label");
  syncRamPair("settings-ram-range", "settings-ram", "settings-ram-label");

  // Cursor-tracking holographic spotlights
  el("instance-hero").addEventListener("pointermove", (e) => {
    const r = e.currentTarget.getBoundingClientRect();
    e.currentTarget.style.setProperty("--mx", `${((e.clientX - r.left) / r.width) * 100}%`);
    e.currentTarget.style.setProperty("--my", `${((e.clientY - r.top) / r.height) * 100}%`);
  });

  el("instances-list").addEventListener("pointermove", (e) => {
    const card = e.target.closest(".inst-card");
    if (!card) return;
    const r = card.getBoundingClientRect();
    card.style.setProperty("--mx", `${e.clientX - r.left}px`);
    card.style.setProperty("--my", `${e.clientY - r.top}px`);
  });

  document.querySelectorAll("#nav-tabs .nav-tab").forEach((btn) => {
    btn.addEventListener("click", () => switchView(btn.dataset.view));
  });
  document.querySelectorAll("[data-close-modal]").forEach((btn) => {
    btn.addEventListener("click", () => closeModal(btn.dataset.closeModal));
  });
  document.querySelectorAll("[data-open-url]").forEach((btn) => {
    btn.addEventListener("click", () => invoke("open_path", { path: btn.dataset.openUrl }).catch(() => {}));
  });

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      document.querySelectorAll(".modal-backdrop:not(.hidden)").forEach((m) => {
        m.classList.add("hidden");
      });
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      if (!el("app-shell").classList.contains("hidden")) {
        e.preventDefault();
        if (state.view === "mods") el("input-search-mods").focus();
        else {
          switchView("instances");
          el("input-search-instances").focus();
        }
      }
    }
  });

  // Legal modals
  el("btn-open-privacy").addEventListener("click", () => openLegalModal("privacy"));
  el("btn-open-terms").addEventListener("click", () => openLegalModal("terms"));

  // Auth gate actions
  el("gate-btn-save-client-id").addEventListener("click", async () => {
    try {
      state.auth = await invoke("set_msa_client_id", {
        clientId: el("gate-input-client-id").value,
      });
      hideGateError();
      renderGateState();
      toast(state.auth.client_id_configured ? "Client ID guardado" : "Client ID eliminado");
    } catch (err) {
      showGateError({ code: "INVALID_CLIENT_ID", title: "Client ID inválido", message: String(err) });
    }
  });

  el("gate-btn-msa-browser").addEventListener("click", async () => {
    hideGateError();
    stopDevicePolling();
    resetStepper(true);
    el("gate-btn-msa-browser").disabled = true;
    el("gate-btn-device").disabled = true;
    el("gate-browser-waiting").classList.remove("hidden");
    try {
      const account = await invoke("msa_login_browser");
      state.auth.account = account;
      toast(`Bienvenido, ${account.username}`);
      renderGateState();
    } catch (err) {
      showGateError(err);
    } finally {
      el("gate-btn-msa-browser").disabled = false;
      el("gate-btn-device").disabled = false;
      el("gate-browser-waiting").classList.add("hidden");
    }
  });

  el("gate-btn-cancel-browser").addEventListener("click", () => {
    invoke("msa_cancel_login").catch(() => {});
  });

  el("gate-btn-device").addEventListener("click", async () => {
    hideGateError();
    resetStepper(true);
    el("gate-btn-device").disabled = true;
    try {
      const start = await invoke("msa_start_device_code");
      state.activeDevice = start;
      el("gate-device-code").textContent = start.user_code;
      el("gate-device-msg").textContent = `Abre ${start.verification_uri} e introduce el código.`;
      el("gate-device-box").classList.remove("hidden");
      scheduleDevicePoll(Math.max(3, start.interval || 5));
    } catch (err) {
      showGateError(err);
    } finally {
      el("gate-btn-device").disabled = false;
    }
  });

  el("gate-btn-open-verify").addEventListener("click", async () => {
    if (!state.activeDevice) return;
    try {
      await navigator.clipboard.writeText(state.activeDevice.user_code);
      toast("Código copiado al portapapeles");
    } catch {
      // ignore
    }
    invoke("open_path", { path: state.activeDevice.verification_uri }).catch(() => {});
  });

  el("gate-btn-cancel-device").addEventListener("click", () => {
    stopDevicePolling();
    resetStepper(false);
  });

  el("gate-btn-no-account").addEventListener("click", () => {
    stopDevicePolling();
    resetStepper(false);
    showGateError(
      {
        code: "NO_MICROSOFT_ACCOUNT",
        title: "Se requiere una cuenta de Microsoft",
        message:
          "Por políticas de Mojang y Microsoft, Ika Launcher requiere una cuenta de Microsoft válida que posea una licencia legítima de Minecraft: Java Edition. No existe modo offline ni omitir inicio de sesión.",
        action_label: "Crear cuenta Microsoft",
        action_url: "https://signup.live.com",
      },
      {
        label: "Comprar Minecraft: Java Edition",
        url: "https://www.minecraft.net/store/minecraft-java-bedrock-edition-pc",
      }
    );
  });

  el("gate-error-dismiss").addEventListener("click", hideGateError);

  el("btn-account").addEventListener("click", () => {
    el("modal-account").classList.remove("hidden");
  });

  el("btn-refresh-session").addEventListener("click", async () => {
    try {
      state.auth.account = await invoke("msa_refresh_session");
      toast("Sesión actualizada y licencia verificada");
      renderGateState();
    } catch (err) {
      toast(err && err.message ? err.message : String(err));
    }
  });

  el("btn-logout").addEventListener("click", async () => {
    await invoke("msa_logout");
    state.auth.account = null;
    state.instancesLoaded = false;
    closeModal("modal-account");
    resetStepper(false);
    hideGateError();
    renderGateState();
    toast("Sesión cerrada");
  });

  // Filters & Create
  document.querySelectorAll("#source-filter-pills .filter-pill").forEach((pill) => {
    pill.addEventListener("click", () => {
      document.querySelectorAll("#source-filter-pills .filter-pill").forEach((p) => p.classList.remove("active"));
      pill.classList.add("active");
      state.sourceFilter = pill.dataset.source;
      renderInstances();
    });
  });

  el("loader-filter-select").addEventListener("change", (e) => {
    state.loaderFilter = e.target.value;
    renderInstances();
  });

  el("btn-toggle-dock").addEventListener("click", () => {
    const expanded = el("view-instances").classList.toggle("dock-expanded");
    el("btn-toggle-dock").textContent = expanded ? "Volver al centro ↓" : "Expandir lista ↑";
  });

  el("input-search-instances").addEventListener("input", (e) => {
    state.searchInstances = e.target.value;
    renderInstances();
  });
  el("btn-refresh-instances").addEventListener("click", () => loadInstances());
  el("btn-open-create").addEventListener("click", openCreateModal);

  document.querySelectorAll("#create-loader-pills .loader-pill").forEach((pill) => {
    pill.addEventListener("click", () => {
      document.querySelectorAll("#create-loader-pills .loader-pill").forEach((p) => p.classList.remove("active"));
      pill.classList.add("active");
      el("create-loader").value = pill.dataset.loader;
      populateLoaderVersions();
    });
  });

  el("create-snapshots").addEventListener("change", () => populateMcVersions(true));
  el("create-mc-filter").addEventListener("input", renderMcVersionOptions);
  el("create-mc").addEventListener("change", populateLoaderVersions);

  el("form-create").addEventListener("submit", async (e) => {
    e.preventDefault();
    const name = el("create-name").value.trim();
    const mcVersion = el("create-mc").value.trim();
    const loader = el("create-loader").value;
    const loaderVersion = loader === "Vanilla" ? null : el("create-loader-ver").value || null;
    const maxMemMb = parseInt(el("create-ram").value, 10) || 4096;
    if (!name || !mcVersion) return;
    el("btn-submit-create").disabled = true;
    el("create-mc-status").textContent = "Creando instancia...";
    try {
      const created = await invoke("create_new_instance", {
        name,
        mcVersion,
        loader,
        loaderVersion,
        maxMemMb,
      });
      closeModal("modal-create");
      toast(`Instancia "${created.name}" creada`);
      await loadInstances(created.path);
    } catch (err) {
      el("create-mc-status").textContent = String(err);
      toast(`Error: ${err}`);
    } finally {
      el("btn-submit-create").disabled = false;
    }
  });

  // Settings modal
  el("btn-browse-java").addEventListener("click", async () => {
    try {
      const picked = await invoke("pick_java_executable");
      if (!picked) return;
      if (!state.javaList) state.javaList = [];
      if (!state.javaList.some((j) => j.path === picked.path)) state.javaList.unshift(picked);
      populateJavaSelect(picked.path);
    } catch (err) {
      toast(`Error: ${err}`);
    }
  });

  el("form-settings").addEventListener("submit", async (e) => {
    e.preventDefault();
    const inst = getSelected();
    if (!inst) return;
    try {
      await invoke("update_instance", {
        instancePath: inst.path,
        changes: {
          name: el("settings-name").value.trim(),
          maxMemMb: parseInt(el("settings-ram").value, 10) || 4096,
          javaPath: el("settings-java").value,
          jvmArgs: el("settings-jvm").value,
        },
      });
      closeModal("modal-settings");
      toast("Ajustes guardados");
      await loadInstances(inst.path);
    } catch (err) {
      toast(`Error: ${err}`);
    }
  });

  // Mods toolbar
  el("input-search-mods").addEventListener("input", (e) => {
    state.searchMods = e.target.value;
    renderMods();
  });
  el("btn-refresh-mods").addEventListener("click", () => {
    const inst = getSelected();
    if (inst) loadMods(inst);
  });
  el("btn-open-mods-folder").addEventListener("click", () => {
    const inst = getSelected();
    if (inst) invoke("open_path", { path: inst.mods_path }).catch((e) => toast(`Error: ${e}`));
  });

  // Console toolbar
  el("select-log-file").addEventListener("change", async (e) => {
    state.selectedLogFile = e.target.value;
    if (state.selectedLogFile === "__live__") {
      renderConsole();
      return;
    }
    const inst = getSelected();
    if (!inst) return;
    const out = el("console-output");
    out.textContent = "Cargando log...";
    try {
      const content = await invoke("read_instance_log", {
        instancePath: inst.path,
        filePath: state.selectedLogFile,
        tailKb: 256,
      });
      out.textContent = content;
      if (el("chk-autoscroll").checked) out.scrollTop = out.scrollHeight;
    } catch (err) {
      out.textContent = `Error: ${err}`;
    }
  });
  el("btn-clear-console").addEventListener("click", () => {
    state.liveLogs = [];
    el("console-output").textContent = "";
  });
  el("btn-copy-console").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(el("console-output").textContent || "");
      toast("Consola copiada");
    } catch {
      toast("No se pudo copiar");
    }
  });
}

async function init() {
  bindEvents();

  listen("auth-step", (ev) => {
    const p = ev.payload || {};
    if (p.step && p.status) updateStepper(p.step, p.status);
  }).catch(() => {});

  listen("mc-launch-progress", (ev) => {
    const p = ev.payload || {};
    if (p.instance && p.message) {
      setStatus(p.instance, p.message, p.stage === "done" ? "running" : "");
      appendLiveLog("SYS", p.message);
    }
  }).catch(() => {});

  listen("mc-game-log", (ev) => {
    const p = ev.payload || {};
    if (p.text) appendLiveLog(p.level || "INFO", p.text);
  }).catch(() => {});

  listen("mc-game-exit", (ev) => {
    const p = ev.payload || {};
    if (p.instance) {
      state.running.delete(normKey(p.instance));
      const msg = p.crashed ? `Cerrado con error (código ${p.code})` : "Juego cerrado";
      setStatus(p.instance, msg, p.crashed ? "error" : "");
      appendLiveLog(p.crashed ? "ERROR" : "SYS", `--- ${msg} ---`);
      renderHero(false);
      renderInstances();
    }
  }).catch(() => {});

  setTimeout(() => document.body.classList.add("app-ready"), 350);
  initAuthGate();
}

window.addEventListener("DOMContentLoaded", init);
