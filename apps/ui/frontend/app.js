const API = "http://127.0.0.1:7878/v1";

// Texts come from the agent (locales/*.json) in the chosen language; English fills any gap.
// Translations are plain text: always set with textContent, never innerHTML.
let STRINGS = {};
let LANG = "en";
// Languages the agent offers: [{code, name}], each name in its own language.
let LANGUAGES = [];
function t(key, args = {}) {
  let s = STRINGS[key];
  if (typeof args.count === "number") {
    const form = new Intl.PluralRules(LANG).select(args.count);
    s = STRINGS[`${key}_${form}`] ?? STRINGS[`${key}_other`] ?? s;
  }
  if (s == null) s = key === "agent_offline" ? "Can't connect to Aegis right now. Try restarting the app." : key;
  return s.replace(/\{\{\s*(\w+)\s*\}\}/g, (m, name) => (name in args ? String(args[name]) : m));
}
function applyStrings() {
  for (const [attr, target] of [["i18n", null], ["i18nPlaceholder", "placeholder"], ["i18nAria", "aria-label"], ["i18nTitle", "title"]]) {
    const sel = "[data-" + attr.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase()) + "]";
    document.querySelectorAll(sel).forEach((el) => {
      const text = t(el.dataset[attr]);
      if (target) el.setAttribute(target, text);
      else el.textContent = text;
    });
  }
  document.documentElement.lang = LANG;
  // Someone who picked a language they can't read can still find this setting.
  const label = document.getElementById("language-label");
  if (label && LANG !== "en") label.textContent = `${t("language")} (Language)`;
}
async function loadStrings() {
  for (let attempt = 0; attempt < 20; attempt++) {
    try {
      const res = await fetch(`${API}/i18n`);
      if (res.ok) {
        const data = await res.json();
        STRINGS = data.strings || {};
        LANG = data.lang || "en";
        LANGUAGES = data.languages || [];
        break;
      }
    } catch (_) {
      /* agent still starting */
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  applyStrings();
}
const stringsReady = loadStrings();

// Theme: "system" (default), "light" or "dark", picked with the button in the top bar.
// Linux web views misreport the system setting, so the app is asked first.
const THEME_MODES = ["system", "light", "dark"];
const THEME_LABELS = {
  system: ["◐", "theme_match_system_click_to_ch"],
  light: ["☀", "theme_light_click_to_change"],
  dark: ["☾", "theme_dark_click_to_change"],
};
async function applyTheme() {
  const mode = localStorage.getItem("aegis-theme") || "system";
  let dark = mode === "dark";
  if (mode === "system") {
    const invoke = window.__TAURI__?.core?.invoke;
    const fromApp = invoke ? await invoke("system_dark").catch(() => null) : null;
    dark = fromApp ?? window.matchMedia("(prefers-color-scheme: dark)").matches;
  }
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  const button = document.getElementById("theme-toggle");
  if (button) {
    const [icon, key] = THEME_LABELS[mode] || THEME_LABELS.system;
    const label = t(key);
    button.textContent = icon;
    button.title = label;
    button.setAttribute("aria-label", label);
  }
}
stringsReady.then(applyTheme);
window.addEventListener("focus", applyTheme);
window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", applyTheme);
document.getElementById("theme-toggle")?.addEventListener("click", () => {
  const mode = localStorage.getItem("aegis-theme") || "system";
  localStorage.setItem("aegis-theme", THEME_MODES[(THEME_MODES.indexOf(mode) + 1) % THEME_MODES.length]);
  applyTheme();
});
let currentStatus = null;
let sessionPassphrase = null;
let agentOnline = false;
let setupStep = 0;
let firstRunSeen = false;
// Folders added with "Add a folder", in the order their cards show.
let setupFolders = [];
let deviceList = [];
let partitionIndex = new Map();
let selectedPartitionPath = null;
// Mount path of the drive "Start a new backup" was chosen for, or null.
let newBackupMount = null;
// What this computer can do with drives; null until the agent answers.
let preflight = null;

const views = Array.from(document.querySelectorAll(".view"));
const statusBanner = document.getElementById("status-banner");
const modalOverlay = document.getElementById("modal-overlay");
const modalTitle = document.getElementById("modal-title");
const modalBody = document.getElementById("modal-body");
const modalField = document.getElementById("modal-field");
const modalPassphrase = document.getElementById("modal-passphrase");
const modalError = document.getElementById("modal-error");
const modalConfirm = document.getElementById("modal-confirm");
const modalCancel = document.getElementById("modal-cancel");
let modalResolve = null;
let modalMode = "passphrase";
let modalOpenerElement = null;
let discontinueDrivePending = null;
let renameDrivePending = null;
let editFoldersPending = null;
let currentView = "dashboard";
const setupSteps = Array.from(document.querySelectorAll(".setup-step"));
const eraseOption = document.getElementById("erase-option");
const erasePhrase = document.getElementById("erase-phrase");
const loadingOverlay = document.getElementById("loading-overlay");
const loadingMessage = document.getElementById("loading-message");

// While a dialog or the loading overlay is up, the page behind can't be focused or clicked.
function setBackgroundInert(on) {
  document.querySelectorAll("#app > :not(#modal-overlay)").forEach((el) => {
    el.toggleAttribute("inert", on);
  });
}

function showLoadingOverlay(message) {
  if (loadingMessage) loadingMessage.textContent = message || t("working");
  if (loadingOverlay) loadingOverlay.classList.remove("hidden");
  setBackgroundInert(true);
}

function hideLoadingOverlay() {
  if (loadingOverlay) loadingOverlay.classList.add("hidden");
  if (modalOverlay.classList.contains("hidden")) setBackgroundInert(false);
}

function showView(id) {
  views.forEach((view) => {
    view.classList.toggle("hidden", view.id !== id);
  });
  document.getElementById("home-btn").classList.toggle("hidden", ["dashboard", "setup", "drive-found"].includes(id));
  document.body.dataset.view = id;
  currentView = id;
  if (id !== "restore") restoreOnlyId = restoreOnlyPass = null;
  if (id !== "setup") leavePassphraseSteps();
  if (id === "setup") {
    fetchDevices();
    fetchPreflight();
  }
}

function setBanner(kind, message) {
  if (!statusBanner) return;
  statusBanner.textContent = message;
  statusBanner.classList.remove("hidden", "warn", "alert");
  if (kind) statusBanner.classList.add(kind);
}

function clearBanner() {
  if (!statusBanner) return;
  statusBanner.classList.add("hidden");
}

function setDisabled(id, disabled) {
  const el = document.getElementById(id);
  if (el) el.disabled = disabled || el.dataset.busy === "1";
}

// Disables a button and shows what's happening until `fn` finishes (no double clicks).
async function withBusy(id, busyText, fn) {
  const button = document.getElementById(id);
  if (!button || button.dataset.busy === "1") return;
  const text = button.textContent;
  button.dataset.busy = "1";
  button.disabled = true;
  button.textContent = busyText;
  try {
    return await fn();
  } finally {
    delete button.dataset.busy;
    button.disabled = false;
    button.textContent = text;
    if (currentStatus) updateActionState(currentStatus);
  }
}

function updateActionState(status) {
  const resticReady = !!status?.restic_available;
  const driveConnected = !!status?.drive?.connected;
  const trusted = !!status?.drive?.trusted;
  const runningDriveIds = status?.running_drive_ids || [];
  const currentDriveRunning = !!(
    status?.drive?.drive_id &&
    Array.isArray(runningDriveIds) &&
    runningDriveIds.includes(status.drive.drive_id)
  );
  const canOperate = agentOnline && resticReady;

  setDisabled("load-snapshots", !canOperate || !trusted);
  setDisabled("restore-run", !canOperate || !trusted);
  setDisabled("restore-selected-run", !canOperate || !trusted);
  // A backup opened with Get files back has no card, so its check is offered here.
  document.getElementById("restore-check").classList.toggle("hidden", !restoreOnlyId);
  setDisabled("restore-check", !canOperate || !trusted || checkingRestore(restoreOnlyId, status));
  setDisabled("eject-drive", !agentOnline || !status?.drive?.mount_path);
  setDisabled("export-recovery", !agentOnline || !trusted);
  document.getElementById("restore-hint")?.classList.toggle("hidden", !agentOnline || (driveConnected && trusted));
}

// The app announces an update it won't install by itself (newer version, not a fix for this
// one); the user installs it with one click. Never shown in a browser without Tauri.
window.__TAURI__?.event?.listen("update-available", (event) => {
  const banner = document.getElementById("update-banner");
  document.getElementById("update-banner-text").textContent =
    t("update_available", { version: event.payload });
  banner.classList.remove("hidden");
});
document.getElementById("update-install")?.addEventListener("click", async () => {
  const invoke = window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke;
  const button = document.getElementById("update-install");
  button.disabled = true;
  button.textContent = t("installing");
  try {
    await invoke("install_update"); // restarts Aegis on success
  } catch (err) {
    uiAlert(String(err), t("update_not_installed"));
    button.disabled = false;
    button.textContent = t("install_and_restart");
  }
});

const BACKUP_STUCK_THRESHOLD_SEC = 30 * 60; // 30 minutes

function renderBanner(status) {
  if (!agentOnline) {
    setBanner("alert", t("agent_offline"));
    return;
  }
  if (status && !status.restic_available) {
    setBanner("warn", t("aegis_is_missing_a_part_it_nee"));
    return;
  }
  if (status?.running && status?.last_run?.started_epoch) {
    const elapsed = Math.floor(Date.now() / 1000) - status.last_run.started_epoch;
    if (elapsed >= BACKUP_STUCK_THRESHOLD_SEC) {
      setBanner("warn", t("backup_has_been_running_for_a"));
      return;
    }
  }
  clearBanner();
}

function openModal({ title, body, mode, drive_id, drive_label, confirmText, cancelText, danger, focusCancel }) {
  return new Promise((resolve) => {
    modalResolve = resolve;
    modalMode = mode;
    modalTitle.textContent = title;
    modalBody.textContent = body;
    modalCancel.textContent = cancelText || t("cancel");
    modalError.textContent = "";
    const typeName = mode === "discontinue" || mode === "delete-backup";
    discontinueDrivePending = typeName && drive_id && drive_label ? { drive_id, drive_label } : null;
    renameDrivePending = mode === "rename-drive" && drive_id ? { drive_id, drive_label: drive_label || "" } : null;

    const needsPassphrase = mode === "passphrase";
    const needsDiscontinue = typeName;
    const needsRename = mode === "rename-drive";
    if (modalField) modalField.classList.toggle("hidden", !needsPassphrase);
    const discontinueField = document.getElementById("modal-discontinue-field");
    const discontinueInput = document.getElementById("modal-discontinue-input");
    const discontinueWipe = document.getElementById("modal-discontinue-wipe");
    if (discontinueField) {
      discontinueField.classList.toggle("hidden", !needsDiscontinue);
      discontinueField.classList.toggle("deleting", mode === "delete-backup");
    }
    if (discontinueInput) {
      discontinueInput.value = "";
      discontinueInput.placeholder = drive_label || "";
      document.getElementById("modal-discontinue-label").textContent = t("type_name_to_confirm", { name: drive_label });
    }
    if (discontinueWipe) discontinueWipe.checked = false;
    const renameField = document.getElementById("modal-rename-field");
    const renameInput = document.getElementById("modal-rename-input");
    if (renameField) renameField.classList.toggle("hidden", !needsRename);
    if (renameInput) {
      renameInput.value = renameDrivePending?.drive_label ?? "";
    }

    if (mode === "alert") {
      modalConfirm.textContent = t("ok");
      modalCancel.classList.add("hidden");
    } else if (mode === "confirm") {
      modalConfirm.textContent = confirmText || t("confirm");
      modalCancel.classList.remove("hidden");
    } else if (mode === "discontinue" || mode === "delete-backup") {
      modalConfirm.textContent = mode === "discontinue" ? t("forget") : t("delete_backup");
      modalCancel.classList.remove("hidden");
    } else if (mode === "rename-drive") {
      modalConfirm.textContent = t("save");
      modalCancel.classList.remove("hidden");
    } else {
      modalConfirm.textContent = t("continue");
      modalCancel.classList.remove("hidden");
    }

    // Risky actions use a red button, and Enter/Space start on Cancel.
    modalConfirm.classList.toggle("danger", !!danger || typeName);
    modalConfirm.classList.toggle("primary", !danger && !typeName);
    modalOpenerElement = document.activeElement;
    setBackgroundInert(true);
    modalOverlay.classList.remove("hidden");
    setTimeout(() => {
      if (needsPassphrase) {
        modalPassphrase.focus();
      } else if (needsDiscontinue && discontinueInput) {
        discontinueInput.focus();
      } else if (needsRename && renameInput) {
        renameInput.focus();
      } else if (focusCancel) {
        modalCancel.focus();
      } else {
        modalConfirm.focus();
      }
    }, 0);
  });
}

// Keeps Tab from leaving the modal while it's open (a basic focus trap).
function trapModalTab(event) {
  if (event.key !== "Tab") return;
  const card = modalOverlay.querySelector(".modal-card");
  if (!card) return;
  const focusable = Array.from(
    card.querySelectorAll('button, input, [href], select, textarea, [tabindex]:not([tabindex="-1"])')
  ).filter((el) => !el.disabled && el.offsetParent !== null);
  if (focusable.length === 0) return;
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

// "Type ERASE to confirm": the English word always works, as does the translated one.
// Accents don't count, so OBRISI works for OBRIŠI.
function isEraseWord(value) {
  const fold = (s) => (s || "").trim().toUpperCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "");
  return fold(value) === "ERASE" || fold(value) === fold(t("erase_word"));
}

function uiAlert(message, title = t("notice")) {
  return openModal({ title, body: message, mode: "alert" });
}

function uiConfirm(message, title = t("confirm"), options = {}) {
  return openModal({ title, body: message, mode: "confirm", ...options });
}

let passphrasePrompt = null;

function requestPassphrase(message) {
  if (!passphrasePrompt) {
    modalPassphrase.value = "";
    // A "Restoring…" overlay would hide the prompt; bring it back once answered.
    const wasLoading = loadingOverlay && !loadingOverlay.classList.contains("hidden");
    if (wasLoading) loadingOverlay.classList.add("hidden");
    passphrasePrompt = openModal({ title: t("passphrase_required"), body: message, mode: "passphrase" })
      .finally(() => {
        passphrasePrompt = null;
        if (wasLoading) loadingOverlay.classList.remove("hidden");
      });
  }
  return passphrasePrompt;
}

// POSTs to an endpoint that needs the backup passphrase. Tries the passphrase this session
// already proved (or the one saved on this computer) first, and asks only when the agent says
// the passphrase is missing or wrong. A passphrase is kept for the session only after the agent
// accepted it, so a typo never sticks. `verifies: false` for calls that accept any passphrase
// up front (starting a backup checks it later). Returns { res, detail }, or null if cancelled.
async function postWithPassphrase(path, payload, promptMessage, { verifies = true } = {}) {
  // Another computer's backup opened with Get files back has its own passphrase, used for it
  // alone and never sent anywhere else.
  const scoped = !!restoreOnlyId && payload.drive_id === restoreOnlyId;
  const remember = (value) => (scoped ? (restoreOnlyPass = value) : (sessionPassphrase = value));
  const post = (passphrase) =>
    fetch(`${API}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...payload, passphrase }),
    });
  let res = await post(scoped ? restoreOnlyPass : sessionPassphrase);
  let detail = res.ok ? "" : await res.text();
  let message = promptMessage;
  while (!res.ok && /passphrase/i.test(detail)) {
    if (/wrong/i.test(detail)) {
      remember(null);
      message = t("that_passphrase_didn_t_open_th");
    }
    const passphrase = await requestPassphrase(message);
    if (!passphrase) return null;
    res = await post(passphrase);
    detail = res.ok ? "" : await res.text();
    if (res.ok && verifies && !currentStatus?.config?.paranoid_mode) {
      remember(passphrase);
    }
  }
  return { res, detail: detail.trim() };
}

function closeModal(value) {
  modalOverlay.classList.add("hidden");
  setBackgroundInert(false);
  const opener = modalOpenerElement;
  modalOpenerElement = null;
  if (opener && typeof opener.focus === "function") setTimeout(() => opener.focus(), 0);
  if (modalResolve) {
    const resolver = modalResolve;
    modalResolve = null;
    resolver(value);
  }
}

async function confirmModal() {
  if (modalMode === "passphrase") {
    const value = modalPassphrase.value;
    if (!value.trim()) {
      modalError.textContent = t("enter_your_passphrase");
      return;
    }
    modalPassphrase.value = "";
    closeModal(value);
    return;
  }
  if (modalMode === "discontinue" || modalMode === "delete-backup") {
    const deleting = modalMode === "delete-backup";
    const input = document.getElementById("modal-discontinue-input");
    const value = (input?.value ?? "").trim();
    if (!discontinueDrivePending) {
      closeModal(false);
      return;
    }
    if (value !== discontinueDrivePending.drive_label) {
      modalError.textContent = t("that_name_doesn_t_match_type_t");
      return;
    }
    modalError.textContent = "";
    const wipe = !deleting && (document.getElementById("modal-discontinue-wipe")?.checked ?? false);
    if (wipe) showLoadingOverlay(t("wiping_drive"));
    if (deleting) showLoadingOverlay(t("deleting_backup"));
    try {
      const res = await fetch(`${API}/drives/${deleting ? "delete-backup" : "discontinue"}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          drive_id: discontinueDrivePending.drive_id,
          confirm_label: value,
          wipe,
        }),
      });
      if (res.ok) {
        closeModal(true);
        await fetchStatus();
        showToast(
          deleting
            ? t("the_backup_was_deleted_from_th")
            : t("this_computer_forgot_the_drive")
        );
      } else {
        const text = await res.text();
        modalError.textContent =
          text && text.trim() ? text.trim() : deleting ? t("couldn_t_delete_the_backup_ple") : t("couldn_t_forget_the_drive_plea");
      }
    } catch (err) {
      modalError.textContent = t("something_went_wrong_please_tr");
    } finally {
      if (wipe || deleting) hideLoadingOverlay();
    }
    return;
  }
  if (modalMode === "rename-drive") {
    const renameInput = document.getElementById("modal-rename-input");
    const value = (renameInput?.value ?? "").trim();
    if (!renameDrivePending) {
      closeModal(false);
      return;
    }
    if (!value) {
      modalError.textContent = t("enter_a_name");
      return;
    }
    modalError.textContent = "";
    try {
      const res = await fetch(`${API}/drives/update`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ drive_id: renameDrivePending.drive_id, label: value }),
      });
      if (res.ok) {
        closeModal(true);
        await fetchStatus();
      } else {
        const text = await res.text();
        modalError.textContent = text && text.trim() ? text.trim() : t("couldn_t_change_the_name_pleas");
      }
    } catch (err) {
      modalError.textContent = t("something_went_wrong_please_tr");
    }
    return;
  }
  closeModal(true);
}

async function fetchStatus() {
  try {
    const res = await fetch(`${API}/status`);
    if (!res.ok) throw new Error("status failed");
    currentStatus = await res.json();
    // Check drive tools and list drives as soon as the agent answers, not seconds later.
    if (!agentOnline) {
      agentOnline = true;
      fetchPreflight();
      fetchDevices();
    }
    renderStatus(currentStatus);
  } catch (err) {
    agentOnline = false;
    renderBanner(null);
    updateActionState(null);
    renderSetup();
    console.error(err);
  }
}

async function fetchDevices() {
  try {
    if (!agentOnline) return;
    const res = await fetch(`${API}/devices`);
    if (!res.ok) throw new Error("devices failed");
    const data = await res.json();
    deviceList = Array.isArray(data.devices) ? data.devices : [];
    renderDevices();
    if (currentStatus) renderDriveStrip(currentStatus);
  } catch (err) {
    console.error(err);
  }
}

async function fetchPreflight() {
  try {
    if (!agentOnline) return;
    const res = await fetch(`${API}/preflight`);
    if (!res.ok) throw new Error("preflight failed");
    preflight = await res.json();
    document.querySelectorAll(".wipe-option").forEach((el) => el.classList.toggle("hidden", !preflight.can_wipe));
    renderSetup();
  } catch (err) {
    console.error(err);
  }
}

function formatLastBackup(epoch) {
  if (epoch == null) return t("never");
  const d = new Date(epoch * 1000);
  const now = Date.now();
  const diffMs = now - d.getTime();
  const diffDays = Math.floor(diffMs / (24 * 60 * 60 * 1000));
  if (diffDays === 0) return t("today");
  if (diffDays === 1) return t("yesterday");
  if (diffDays < 7) return t("days_ago", { count: diffDays });
  return d.toLocaleDateString(LANG);
}

function formatGB(bytes) {
  return (bytes / (1024 * 1024 * 1024)).toFixed(1);
}

// A drive can hold several backups (e.g. one per company). The UI acts on one at a time:
// the one picked here, else the agent's default (status.drive.drive_id).
let pickedInstanceId = null;
// A backup from another computer opened only to get files back ("Get files back"). The agent
// doesn't list it as one of this drive's backups, so Restore acts on it while that view is open.
let restoreOnlyId = null;
let restoreOnlyPass = null;

function applyPickedInstance(status) {
  const ids = status?.drive?.instance_ids || [];
  const trusted = status?.trusted_drives || [];
  if (restoreOnlyId && currentView === "restore" && status?.drive) {
    status.drive.drive_id = restoreOnlyId;
    status.drive.trusted = !!status.drive.connected;
  } else if (pickedInstanceId && ids.includes(pickedInstanceId)) {
    status.drive.drive_id = pickedInstanceId;
    const t = trusted.find((d) => d.drive_id === pickedInstanceId);
    if (t) status.drive.label = t.label;
  }
  document.querySelectorAll(".instance-picker-row").forEach((row) => {
    row.classList.toggle("hidden", ids.length < 2);
  });
  document.querySelectorAll(".instance-picker").forEach((sel) => {
    const want = ids.join(",");
    if (sel.dataset.ids !== want) {
      sel.dataset.ids = want;
      sel.replaceChildren(
        ...ids.map((id) => {
          const opt = document.createElement("option");
          opt.value = id;
          opt.textContent = trusted.find((d) => d.drive_id === id)?.label || id.slice(0, 8);
          return opt;
        })
      );
    }
    if (status?.drive?.drive_id) sel.value = status.drive.drive_id;
  });
}

document.addEventListener("change", (e) => {
  if (!e.target.classList?.contains("instance-picker")) return;
  pickedInstanceId = e.target.value;
  // The backup list on Restore belongs to the previous backup: clear it.
  document.getElementById("snapshot-list").innerHTML = "";
  document.getElementById("snapshot-summary").textContent = "";
  browseTreeReset();
  if (currentStatus) renderStatus(currentStatus);
});

function renderStatus(status) {
  applyPickedInstance(status);
  syncConfigUI(status);

  // Setup opens by itself on the very first start only, not after forgetting the last drive.
  if (!status.first_run) firstRunSeen = true;
  if (status.first_run && !firstRunSeen) {
    firstRunSeen = true;
    openSetup();
  }
  renderBanner(status);
  updateActionState(status);
  renderSetup();
  renderHome(status);
  renderDriveFound(status);
}

// A drive with backups this computer doesn't know: ask what to do with them. Once per plug-in:
// a choice or Not now keeps it away until the drive is unplugged.
let driveFoundDismissed = null;

function driveFoundKey(status) {
  const d = status?.drive;
  return d?.connected && d.unknown_backups > 0 ? d.mount_path : null;
}

function renderDriveFound(status) {
  const key = driveFoundKey(status);
  if (driveFoundDismissed && key !== driveFoundDismissed) driveFoundDismissed = null;
  if (currentView === "drive-found") {
    if (!key) return showView("dashboard");
  } else {
    // Never over a dialog or half-way through something; the first run's setup is still on step 1.
    const free = currentView === "dashboard" || (currentView === "setup" && setupStep === 0);
    if (!key || key === driveFoundDismissed || !free || !modalOverlay.classList.contains("hidden")) return;
    showView("drive-found");
  }
  const count = status.drive.unknown_backups;
  document.getElementById("drive-found-drive").textContent = pluggedInText(status.drive);
  document.getElementById("drive-found-title").textContent = t("drive_found_title", { count });
  document.getElementById("drive-found-lead").textContent = t("drive_found_lead", { count });
}

function leaveDriveFound() {
  driveFoundDismissed = driveFoundKey(currentStatus);
}

// "Continue a backup here": the passphrase picks which of the drive's backups; setting the drive
// up with it adopts that backup (the agent answers existing: true). A passphrase that opens none
// of them asks again and creates nothing. "Get files back" (restoreOnly) opens that backup for
// Restore only: nothing on the drive changes and nothing is ever backed up into it.
async function continueBackupHere(restoreOnly = false) {
  const mount_path = currentStatus?.drive?.mount_path;
  const config = currentStatus?.config || {};
  let message = t("type_the_passphrase_of_the_bac");
  for (;;) {
    const passphrase = await requestPassphrase(message);
    if (!passphrase) return;
    showLoadingOverlay(t("opening_drive"));
    let res;
    try {
      res = await fetch(`${API}/drives/setup`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          mount_path,
          label: null,
          backup_sources: null,
          passphrase,
          remember_passphrase: !!config.remember_passphrase,
          paranoid_mode: !!config.paranoid_mode,
          ...(restoreOnly ? { restore_only: true } : {}),
        }),
      });
    } catch (err) {
      console.error(err);
      return uiAlert(t("setup_failed_check_your_connec"));
    } finally {
      hideLoadingOverlay();
    }
    if (res.status === 409) {
      message = t("that_passphrase_didn_t_open_th");
      continue;
    }
    if (!res.ok) return uiAlert(formatErrorMessage(await res.text(), false), t("setup_failed"));
    const data = await res.json();
    leaveDriveFound();
    if (restoreOnly) {
      restoreOnlyId = data.drive_id;
      restoreOnlyPass = config.paranoid_mode ? null : passphrase;
      openRestore(data.drive_id);
      return fetchStatus();
    }
    pickedInstanceId = data.drive_id;
    showView("dashboard");
    await fetchStatus();
    return showHandoverInfo(data);
  }
}

// "Start a new backup": the usual setup, this drive picked. Its setup creates a separate backup
// without asking again whether to.
async function startNewBackupHere() {
  const mount = currentStatus?.drive?.mount_path;
  leaveDriveFound();
  openSetup();
  newBackupMount = mount;
  await fetchDevices();
  const sel = [...partitionIndex.values()].find((s) => s.mountpoint && s.mountpoint === mount);
  if (!sel) return;
  selectedPartitionPath = sel.partition.path;
  document.querySelectorAll('input[name="setup-drive"]').forEach((i) => (i.checked = i.value === selectedPartitionPath));
  renderSetup();
}

function formatWhen(epoch) {
  const day = formatLastBackup(epoch);
  const time = new Date(epoch * 1000).toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit" });
  if (day === t("today")) return t("today_at", { time });
  if (day === t("yesterday")) return t("yesterday_at", { time });
  return day;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

function button(className, text, onClick, disabled = false) {
  const b = el("button", className, text);
  b.type = "button";
  b.disabled = disabled;
  b.addEventListener("click", onClick);
  return b;
}

// "<drive> is plugged in", named as the drive list names it; the device list may arrive after
// the status, so the drive strip refreshes both places.
function pluggedInText(drive) {
  const dev = deviceList.find((d) => (d.partitions || []).some((p) => (p.mountpoints || []).includes(drive.mount_path)));
  return t("drive_plugged_in", { name: dev?.model || t("usb_drive") });
}

// The plugged-in drive: its name, free space and Eject. A drive with no backup known here
// shows too; the header's Add backup sets it up.
function renderDriveStrip(status) {
  const strip = document.getElementById("drive-strip");
  const drive = status.drive;
  strip.classList.toggle("hidden", !drive?.connected);
  if (!drive?.connected) return;
  document.getElementById("drive-strip-name").textContent = pluggedInText(drive);
  document.getElementById("drive-found-drive").textContent = pluggedInText(drive);
  const free = drive.free_bytes;
  const total = drive.total_bytes;
  const known = typeof free === "number" && typeof total === "number" && total > 0;
  document.getElementById("drive-strip-space").classList.toggle("hidden", !known);
  strip.classList.toggle("low", known && free < total * 0.1);
  if (!known) return;
  document.getElementById("drive-strip-bar").style.width = `${Math.round((1 - free / total) * 100)}%`;
  document.getElementById("drive-strip-free").textContent = t("gb_free", { free: formatGB(free), total: formatGB(total) });
}

// A run saved by an older version has no drive_id: it shows on no card.
function lastRunOf(d, status) {
  const run = status.last_run;
  return run?.finished_epoch && run.drive_id === d.drive_id ? run : null;
}

// The agent is checking that files come back from this backup.
function checkingRestore(id, status) {
  return (status?.restore_test_drive_ids || []).includes(id);
}

// Its last run failed after its last good backup.
function backupFailed(d, status) {
  const run = lastRunOf(d, status);
  return run?.status === "Failed" && (d.last_backup_epoch || 0) < run.started_epoch;
}

// "running" (a backup or restore check), "problem" (its last run failed after its last good
// backup, or its files didn't come back right), "ready" (drive plugged in) or "away".
function cardState(d, status) {
  if ((status.running_drive_ids || []).includes(d.drive_id) || checkingRestore(d.drive_id, status)) return "running";
  if (backupFailed(d, status) || d.restore_test?.ok === false) return "problem";
  return d.is_connected ? "ready" : "away";
}

// "Copying 1,204 of 1,940 files. About 4 minutes left." The time is guessed from how long
// the run took so far, once there is enough of it to go by.
function progressSentence(prog, run) {
  if (!prog.total_files) return prog.message || "";
  let text = t("copying_files", { done: prog.files_done.toLocaleString(LANG), total: prog.total_files.toLocaleString(LANG) });
  const p = prog.percent_done || 0;
  if (run && !run.finished_epoch && p >= 0.05 && p < 1) {
    const elapsed = Date.now() / 1000 - run.started_epoch;
    text += " " + t("about_minutes_left", { count: Math.max(1, Math.round((elapsed * (1 - p)) / p / 60)) });
  }
  return text;
}

function renderHome(status) {
  renderDriveStrip(status);
  const running = status.running_drive_ids || [];
  const progress = status.backup_progress || {};
  const list = document.getElementById("backup-cards");
  // An open ⋯ menu stays put; the next refresh after it closes catches up.
  if (list.querySelector(".card-menu:not(.hidden)")) return;
  const backups = status.trusted_drives || [];
  // Rebuild only when something shown changed, so keyboard focus isn't lost every refresh.
  const shown = JSON.stringify([backups, running, progress, status.last_run, status.restic_available, status.config?.reminder_days, status.restore_test_drive_ids]);
  if (list.dataset.shown === shown) return;
  list.dataset.shown = shown;
  document.getElementById("home-empty").classList.toggle("hidden", backups.length > 0);
  document.getElementById("home-title").classList.toggle("hidden", backups.length === 0);
  list.replaceChildren(...backups.map((d) => backupCard(d, status)));
}

// The agent runs one backup per drive at a time; backups on other drives don't wait.
function driveBusy(d, status) {
  const here = status.drive?.instance_ids || [];
  const sameDrive = here.includes(d.drive_id) ? here : [d.drive_id];
  return [...(status.running_drive_ids || []), ...(status.restore_test_drive_ids || [])].some((id) => sameDrive.includes(id));
}

function backupCard(d, status) {
  const state = cardState(d, status);
  const name = d.label || t("this_backup");
  const last = d.last_backup_epoch;
  const canRun = agentOnline && status.restic_available;
  const busy = driveBusy(d, status);
  const card = el("article", `backup-card ${state}`);
  card.dataset.driveId = d.drive_id;
  const head = el("div", "card-head");
  const badge = el("span", "badge");
  head.append(el("h3", "card-name", name), badge);
  card.append(head);
  const actions = el("div", "card-actions");
  let sentence = "";

  if (state === "running" && checkingRestore(d.drive_id, status)) {
    badge.classList.add("accent");
    badge.textContent = t("checking_restore");
    card.append(el("div", "card-big", t("test_restore")));
    sentence = t("testing_restore_body");
  } else if (state === "running") {
    const prog = status.backup_progress?.[d.drive_id];
    const queued = prog?.message === t("waiting_for_other_backup");
    badge.classList.add("accent");
    badge.textContent = queued ? t("waiting") : t("backing_up");
    if (queued) {
      sentence = prog.message;
    } else if (!prog) {
      // Started, but no progress reported yet.
      card.append(el("div", "card-big", t("backing_up_dots")));
    } else {
      const pct = Math.round((prog.percent_done || 0) * 100);
      const meter = el("div", "meter");
      const bar = el("div", "meter-bar");
      bar.style.width = `${pct}%`;
      meter.append(bar);
      card.append(el("div", "card-big", `${pct}%`), meter);
      // The run's start time only says how long this backup took if the run is this backup's.
      const run = status.last_run?.drive_id === d.drive_id ? status.last_run : null;
      sentence = progressSentence(prog, run);
    }
  } else if (state === "problem" && backupFailed(d, status)) {
    badge.classList.add("danger");
    badge.textContent = t("didn_t_finish");
    sentence = lastRunOf(d, status).message;
    actions.append(button("btn primary", t("try_again"), () => startBackup(d.drive_id), !d.is_connected || !canRun || busy));
  } else if (state === "problem") {
    badge.classList.add("danger");
    badge.textContent = t("restore_check_failed_badge");
    sentence = t("restore_test_failed_body");
    actions.append(button("btn primary", t("try_again"), () => checkRestore(d.drive_id), !d.is_connected || !canRun || busy));
  } else if (state === "ready") {
    badge.classList.add(last ? "ok" : "accent");
    badge.textContent = last ? t("up_to_date") : t("connected");
    const when = el("div", "card-when");
    if (last) {
      when.innerHTML =
        '<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
    }
    when.append(el("span", "card-big", last ? formatWhen(last) : t("never")));
    card.append(when);
    const run = lastRunOf(d, status);
    sentence = run && run.status !== "Failed" ? run.message : "";
    actions.append(
      button("btn primary", t("back_up_now"), () => startBackup(d.drive_id), !canRun || busy),
      button("btn secondary", t("restore"), () => openRestore(d.drive_id), !canRun)
    );
  } else {
    const reminder = status.config?.reminder_days || 0;
    const overdue = reminder > 0 && (!last || Date.now() / 1000 - last >= reminder * 86400);
    badge.classList.add(overdue ? "warn" : "muted");
    // Badge: how long ago ("9 days ago"); sentence: the date itself.
    const days = Math.floor((Date.now() / 1000 - last) / 86400);
    badge.textContent = last ? new Intl.RelativeTimeFormat(LANG, { numeric: "auto" }).format(-days, "day") : t("never");
    card.append(el("div", "card-big", t("plug_in_its_drive")));
    const date = last ? new Date(last * 1000).toLocaleDateString(LANG, { dateStyle: "long" }) : "";
    sentence = last ? t("last_backup_when", { when: date }) : "";
    actions.append(button("btn secondary", t("restore"), () => {}, true));
  }

  if (sentence) card.append(el("p", "card-sentence", sentence));
  if (d.restore_test?.ok && state !== "running") {
    const when = new Date(d.restore_test.epoch * 1000).toLocaleDateString(LANG, { dateStyle: "long" });
    card.append(el("p", "card-sentence", t("restore_works_checked", { when })));
  }
  const labels = Array.isArray(d.backup_source_labels) ? d.backup_source_labels : [];
  if (labels.length) card.append(el("div", "card-folders", labels.join(" · ")));
  if (state !== "running") actions.append(cardMenu(d));
  card.append(actions);
  return card;
}

function openRestore(driveId) {
  if (pickedInstanceId !== driveId) {
    pickedInstanceId = driveId;
    document.getElementById("snapshot-list").innerHTML = "";
    document.getElementById("snapshot-summary").textContent = "";
    browseTreeReset();
  }
  showView("restore");
  if (currentStatus) renderStatus(currentStatus);
}

// The ⋯ button and its menu. Arrow keys move, Escape closes and returns to the button.
function cardMenu(d) {
  const name = d.label || "";
  const more = el("button", "icon-btn", "⋯");
  more.type = "button";
  more.setAttribute("aria-label", t("more_options_for", { name: name || t("this_backup") }));
  more.setAttribute("aria-haspopup", "menu");
  more.setAttribute("aria-expanded", "false");
  const menu = el("div", "card-menu hidden");
  menu.setAttribute("role", "menu");
  const close = (focusButton) => {
    menu.classList.add("hidden");
    more.setAttribute("aria-expanded", "false");
    if (focusButton) more.focus();
  };
  const item = (text, needsDrive, action, busy = false) => {
    const b = button("card-menu-item", text, () => {
      close(true);
      action();
    }, (needsDrive && !d.is_connected) || busy);
    b.setAttribute("role", "menuitem");
    if (b.disabled) b.title = busy ? t("wait_until_this_backup_s_backu") : t("plug_in_the_drive_with_this_ba");
    return b;
  };
  const typed = (mode, title, body) => () => openModal({ title, body, mode, drive_id: d.drive_id, drive_label: name });
  menu.append(
    item(t("folders_dots"), true, () => openEditFoldersModal(d)),
    item(t("rename"), true, typed("rename-drive", t("rename"), t("change_the_name_aegis_shows_fo"))),
    item(t("check_restore_works"), true, () => checkRestore(d.drive_id), currentStatus && driveBusy(d, currentStatus)),
    item(t("save_drive_details"), false, async () => {
      const dir = await pickFolder();
      if (dir) exportRecoveryKit(d.drive_id, dir);
    }),
    item(t("forget_on_this_computer"), false, typed("discontinue", t("forget_this_drive_on_this_comp"), t("forget_body"))),
    item(t("delete_from_drive"), true, typed("delete-backup", t("delete_from_drive_title", { name: name || t("this_backup") }), t("delete_from_drive_body")))
  );
  const items = () => Array.from(menu.querySelectorAll("button:not(:disabled)"));
  const open = () => {
    menu.classList.remove("hidden");
    more.setAttribute("aria-expanded", "true");
    items()[0]?.focus();
  };
  // Keeps focus where it is, so the menu's focusout doesn't close it just before the click.
  // Safari (macOS) drops focus on any mouse press on a button, menu items included.
  more.addEventListener("mousedown", (e) => e.preventDefault());
  menu.addEventListener("mousedown", (e) => e.preventDefault());
  more.addEventListener("click", () => (menu.classList.contains("hidden") ? open() : close(true)));
  more.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowDown") return;
    e.preventDefault();
    open();
  });
  menu.addEventListener("keydown", (e) => {
    const list = items();
    const i = list.indexOf(document.activeElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      list[(i + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length]?.focus();
    } else if (e.key === "Escape") {
      e.preventDefault();
      close(true);
    }
  });
  // Tabbing away or clicking elsewhere closes it.
  menu.addEventListener("focusout", (e) => {
    if (!menu.contains(e.relatedTarget) && e.relatedTarget !== more) close(false);
  });
  const wrap = el("div", "card-more-wrap");
  wrap.append(more, menu);
  return wrap;
}

// Stored in English; the agent shows them in the current language (display_label).
const DEFAULT_SOURCES = [
  { label: "Documents", path: "~/Documents" },
  { label: "Pictures", path: "~/Pictures" },
  { label: "Desktop", path: "~/Desktop" },
];

// A default folder's name in the current language.
function shownLabel(src) {
  const i = DEFAULT_SOURCES.findIndex((d) => d.path === src.path && d.label === src.label);
  return i < 0 ? src.label : t(["documents", "pictures", "desktop"][i]);
}

function pathMatches(pathA, pathB) {
  const n = (s) => (s || "").replace(/\/$/, "");
  const a = n(pathA);
  const b = n(pathB);
  if (a === b) return true;
  const lastB = b.split("/").filter(Boolean).pop() || b;
  return a === lastB || a.endsWith("/" + lastB);
}

function openEditFoldersModal(d) {
  editFoldersPending = {
    drive_id: d.drive_id,
    drive_label: d.label || "",
    backup_sources: Array.isArray(d.backup_sources) ? d.backup_sources : [],
  };
  const docs = document.getElementById("edit-folders-docs");
  const pics = document.getElementById("edit-folders-pics");
  const desktop = document.getElementById("edit-folders-desktop");
  if (docs) docs.checked = editFoldersPending.backup_sources.some((s) => pathMatches(s.path, "~/Documents"));
  if (pics) pics.checked = editFoldersPending.backup_sources.some((s) => pathMatches(s.path, "~/Pictures"));
  if (desktop) desktop.checked = editFoldersPending.backup_sources.some((s) => pathMatches(s.path, "~/Desktop"));
  editFoldersCustomSources = editFoldersPending.backup_sources.filter(
    (s) =>
      !pathMatches(s.path, "~/Documents") &&
      !pathMatches(s.path, "~/Pictures") &&
      !pathMatches(s.path, "~/Desktop")
  );
  renderEditFoldersCustomList();
  const title = document.getElementById("edit-folders-title");
  if (title) title.textContent = `${t("edit_folders")} — ${editFoldersPending.drive_label || t("drive")}`;
  document.getElementById("edit-folders-error").textContent = "";
  document.getElementById("edit-folders-custom-label").value = "";
  document.getElementById("edit-folders-custom-path").value = "";
  editFoldersOpenerElement = document.activeElement;
  document.getElementById("edit-folders-overlay").classList.remove("hidden");
  setTimeout(() => docs?.focus(), 0);
}

let editFoldersOpenerElement = null;

function closeEditFoldersModal() {
  document.getElementById("edit-folders-overlay").classList.add("hidden");
  editFoldersPending = null;
  if (editFoldersOpenerElement && typeof editFoldersOpenerElement.focus === "function") {
    editFoldersOpenerElement.focus();
  }
  editFoldersOpenerElement = null;
}

let editFoldersCustomSources = [];

function renderEditFoldersCustomList() {
  renderFolderChips(document.getElementById("edit-folders-custom-list"), editFoldersCustomSources, renderEditFoldersCustomList);
}

async function saveEditFolders() {
  if (!editFoldersPending) return;
  addPendingFolders();
  const docs = document.getElementById("edit-folders-docs");
  const pics = document.getElementById("edit-folders-pics");
  const desktop = document.getElementById("edit-folders-desktop");
  const backup_sources = [];
  if (docs?.checked) backup_sources.push(DEFAULT_SOURCES[0]);
  if (pics?.checked) backup_sources.push(DEFAULT_SOURCES[1]);
  if (desktop?.checked) backup_sources.push(DEFAULT_SOURCES[2]);
  backup_sources.push(...editFoldersCustomSources);
  const errEl = document.getElementById("edit-folders-error");
  try {
    const res = await fetch(`${API}/drives/update`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        drive_id: editFoldersPending.drive_id,
        backup_sources,
      }),
    });
    if (res.ok) {
      const driveId = editFoldersPending.drive_id;
      const before = new Set((editFoldersPending.backup_sources || []).map((s) => s.path));
      const added = backup_sources.some((s) => !before.has(s.path));
      closeEditFoldersModal();
      await fetchStatus();
      // New folders aren't in any backup yet: back up now if the drive is here.
      const connected = (currentStatus?.trusted_drives || []).some((d) => d.drive_id === driveId && d.is_connected);
      if (added && connected) {
        showToast(t("folders_saved_backing_up_now_t"));
        startBackup(driveId);
      }
    } else {
      const text = await res.text();
      errEl.textContent = text && text.trim() ? text.trim() : t("couldn_t_update_folders_please");
    }
  } catch (err) {
    errEl.textContent = t("something_went_wrong_please_tr");
  }
}

// Native folder picker (desktop app). Returns the chosen path, or null.
const folderPicker = () => window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke;
async function pickFolder() {
  const invoke = folderPicker();
  if (typeof invoke !== "function") {
    uiAlert(t("type_the_folder_location_in_th"));
    return null;
  }
  try {
    const path = await invoke("select_folder");
    return typeof path === "string" && path ? path : null;
  } catch (err) {
    console.error(err);
    return null;
  }
}

// A folder picked or typed in Edit folders but not yet added with Add is added on Save, so it
// isn't silently left out.
function addPendingFolders() {
  if (document.getElementById("edit-folders-custom-path").value.trim())
    addCustomFolder(editFoldersCustomSources, "edit-folders-custom-label", "edit-folders-custom-path", renderEditFoldersCustomList);
}

function folderName(path) {
  return path.split(/[\\/]/).filter(Boolean).pop() || t("folder");
}

// "Add" next to a custom folder: the name defaults to the folder's own name.
function addCustomFolder(list, labelId, pathId, render) {
  const labelEl = document.getElementById(labelId);
  const pathEl = document.getElementById(pathId);
  const path = pathEl.value.trim();
  if (!path) {
    uiAlert(t("choose_a_folder_first"));
    return;
  }
  const label = labelEl.value.trim() || folderName(path);
  const clash = folderClash(list, label, path);
  if (clash) {
    uiAlert(clash, t("add_folder"));
    return;
  }
  list.push({ label, path });
  labelEl.value = "";
  pathEl.value = "";
  render();
}

function openFolderPath(path) {
  const invoke = window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke;
  if (typeof invoke !== "function") {
    return;
  }
  invoke("open_path", { path }).catch((err) => {
    console.error(err);
    uiAlert(typeof err === "string" ? err : t("could_not_open_path"), t("open_folder"));
  });
}

let renderedDevicesKey = null;

const USB_ICON =
  '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="7" y="2" width="10" height="8" rx="1"/><path d="M5 10h14v8a4 4 0 0 1-4 4H9a4 4 0 0 1-4-4z"/><path d="M10 5h.01M14 5h.01"/></svg>';

// Whether other computers can read the drive as it is: [badge colour, text], or null.
function fsBadge(fstype) {
  const fs = (fstype || "").toLowerCase();
  if (!fs) return ["warn", t("needs_erasing_before_aegis_can")];
  if (["exfat", "vfat", "fat", "fat32", "msdos"].includes(fs)) return ["ok", t("works_on_windows_mac_and_linux")];
  if (fs === "ntfs") return ["warn", t("only_readable_on", { os: "Windows" })];
  if (["apfs", "hfs", "hfsplus"].includes(fs)) return ["warn", t("only_readable_on", { os: "Mac" })];
  if (["ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "jfs", "reiserfs", "zfs"].includes(fs))
    return ["warn", t("only_readable_on", { os: "Linux" })];
  return null;
}

// The drive's model, else its volume name (Windows, macOS). A Linux device name ("sdb" of
// /dev/sdb) says nothing to a person.
function driveName(device) {
  return device.model || (device.path.startsWith("/dev/") ? "" : device.name) || t("usb_drive");
}

// Step 1: one radio card per usable part of each drive. Internal disks are listed but never
// picked by themselves.
function renderDevices() {
  const key = JSON.stringify(deviceList);
  if (key === renderedDevicesKey) return;
  renderedDevicesKey = key;
  partitionIndex = new Map();
  const cards = [];
  deviceList.forEach((device) => {
    const parts = device.partitions?.length
      ? device.partitions
      : [{ path: device.path, size: device.size, fstype: null, mountpoints: [], _wholeDisk: true }];
    parts.forEach((part, i) => {
      partitionIndex.set(part.path, { device, partition: part, mountpoint: part.mountpoints?.[0] || "" });
      const card = el("label", "choice-card");
      const input = el("input");
      input.type = "radio";
      input.name = "setup-drive";
      input.value = part.path;
      input.addEventListener("change", () => {
        selectedPartitionPath = part.path;
        renderSetup();
      });
      const icon = el("span", "choice-icon");
      icon.innerHTML = USB_ICON;
      const text = el("span", "choice-text");
      const name = driveName(device);
      const size = (part.size || device.size || "").replace(/^([\d.,]+)\s*([KMGT])$/, "$1 $2B");
      text.append(
        el("span", "choice-name", parts.length > 1 ? `${name} · ${t("part_of_drive", { n: i + 1 })}` : name),
        el("span", "choice-meta", part.free_bytes != null ? t("size_free", { size, free: formatBytes(part.free_bytes) }) : size)
      );
      const badges = el("span", "choice-badges");
      const fs = fsBadge(part.fstype);
      if (fs) badges.append(el("span", `badge ${fs[0]}`, fs[1]));
      if (device.internal) badges.append(el("span", "badge", t("this_computer_s_own_drive")));
      card.append(input, icon, text, badges);
      cards.push(card);
    });
  });
  document.getElementById("setup-drives").replaceChildren(...cards);
  const lost = selectedPartitionPath && !partitionIndex.has(selectedPartitionPath);
  if (!partitionIndex.has(selectedPartitionPath)) {
    selectedPartitionPath = [...partitionIndex.values()].find((s) => !s.device.internal)?.partition.path || null;
  }
  // The drive was unplugged on a later step: back to step 1; the folder choices stay.
  if (lost && currentView === "setup" && (setupStep === 1 || setupStep === 2) && loadingOverlay.classList.contains("hidden")) {
    setupStep = 0;
    cancelSizeWait();
  }
  document.querySelectorAll('input[name="setup-drive"]').forEach((i) => (i.checked = i.value === selectedPartitionPath));
  renderSetup();
}

function getSelectedPartition() {
  if (!selectedPartitionPath) return null;
  return partitionIndex.get(selectedPartitionPath) || null;
}

// The one thing that stops the chosen drive from being set up on this computer, or "".
function setupProblem(sel) {
  if (!preflight || !sel) return "";
  if (!preflight.restic) return t("aegis_is_missing_a_part_it_nee");
  if (eraseOption.checked && !preflight.can_format) return t("aegis_can_t_erase_drives_on_th2");
  if ((eraseOption.checked || !sel.mountpoint) && !preflight.can_mount) return t("aegis_can_t_open_drives_on_thi");
  return "";
}

// The folders ticked on step 2, defaults first.
function setupSources() {
  return Array.from(document.querySelectorAll("#setup-folders input")).flatMap((box, i) =>
    box.checked ? [i < DEFAULT_SOURCES.length ? DEFAULT_SOURCES[i] : setupFolders[i - DEFAULT_SOURCES.length]] : []
  );
}

// First run, Add backup and the empty home all start here.
function openSetup() {
  setupStep = 0;
  newBackupMount = null;
  setupFolders = [];
  folderSizes = new Map();
  measuring = new Map();
  cancelSizeWait();
  document.querySelectorAll("#setup-folders .folder-card.custom").forEach((card) => card.remove());
  document.querySelectorAll("#setup-folders input").forEach((box) => (box.checked = true));
  document.getElementById("setup-name").value = "";
  document.getElementById("setup-erase").classList.add("hidden");
  eraseOption.checked = false;
  erasePhrase.value = "";
  clearPassphraseFields("passphrase", "passphrase-confirm");
  showView("setup");
  resetPassphraseStep(!!(currentStatus?.first_run || currentStatus?.config?.remember_passphrase));
  renderSetup();
}

function renderSetup() {
  setupSteps.forEach((step, i) => step.classList.toggle("hidden", i !== setupStep));
  document.querySelectorAll("#setup-steps li").forEach((li, i) => {
    li.className = i < setupStep ? "done" : i === setupStep ? "current" : "";
    if (i === setupStep) li.setAttribute("aria-current", "step");
    else li.removeAttribute("aria-current");
  });
  // Without the desktop app's folder picker (a plain browser) there is no way to add a folder.
  document.getElementById("add-folder").classList.toggle("hidden", !folderPicker());
  const sel = getSelectedPartition();
  const problem = setupProblem(sel);
  const problemEl = document.getElementById("setup-problem");
  problemEl.textContent = problem;
  problemEl.classList.toggle("hidden", !problem);
  // Step 4 of a new backup: the drive is set up, so there is no way back, only Finish.
  const saving = setupStep === 3 && !!saveStep;
  const saved = document.getElementById("passphrase-saved").checked;
  const back = document.getElementById("setup-back");
  back.textContent = t(setupStep === 3 ? "not_now" : "back");
  back.disabled = setupStep === 0 && !!currentStatus?.first_run && !(currentStatus.trusted_drives || []).length;
  back.classList.toggle("hidden", saving);
  document.getElementById("setup-finish-note").classList.toggle("hidden", !saving || saved);
  document.getElementById("setup-erase-link").classList.toggle("hidden", setupStep !== 0);
  const next = document.getElementById("setup-next");
  if (setupStep === 1) renderFolderSizes(sel);
  if (setupStep === 2) renderPassphraseStep(sel);
  next.textContent = waitingForSizes
    ? t("counting")
    : saving
      ? t("finish")
      : t(["continue", "continue", "set_up_this_drive", "run_first_backup_now"][setupStep]);
  next.disabled =
    setupStep === 0 ? !sel || !!problem
    : setupStep === 1 ? !setupSources().length || !setupSpace(sel).fits || waitingForSizes
    : setupStep === 2 ? !typingOwnPassphrase(sel) && !suggestedPassphrase
    : saving ? !saved
    : setupStep === 3 ? (currentStatus?.running_drive_ids || []).includes(pickedInstanceId)
    : false;
  if (setupStep === 3) {
    renderSaveStep(currentStatus);
    if (!saving) updateSetupSummary(currentStatus);
  }
}

async function setupNext() {
  const sel = getSelectedPartition();
  if (setupStep === 0) {
    if (!sel.partition.fstype && !eraseOption.checked) {
      showErase();
      return uiAlert(t("this_drive_needs_erasing_first"));
    }
    if (eraseOption.checked && !isEraseWord(erasePhrase.value)) return uiAlert(t("type_erase_in_the_box_to_confi"));
  }
  if (setupStep === 1 && !(await sizesLetContinue())) return;
  if (setupStep === 2) return finishSetup(sel);
  if (setupStep === 3 && saveStep) return showView("dashboard");
  if (setupStep === 3) {
    showView("dashboard");
    return startBackup(pickedInstanceId);
  }
  setupStep += 1;
  if (setupStep === 1) measureFolders(true);
  renderSetup();
}

function setupBack() {
  cancelSizeWait();
  if (setupStep === 0 || setupStep === 3) return showView("dashboard");
  setupStep -= 1;
  if (setupStep === 1) measureFolders(true);
  renderSetup();
}

// "Erase a drive first…": the erase box, ticked, waiting for ERASE.
function showErase() {
  document.getElementById("setup-erase").classList.remove("hidden");
  eraseOption.checked = true;
  erasePhrase.focus();
  renderSetup();
}

// Documents, Pictures or Desktop right in a home folder: the card already shown for it.
function defaultFolderIndex(path) {
  const m = path.match(/^(?:\/home\/[^/]+|\/Users\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)[\\/]([^\\/]+)[\\/]?$/);
  return m ? DEFAULT_SOURCES.findIndex((s) => s.path === `~/${m[1]}`) : -1;
}

// "Add a folder": only the folder picker, never a typed path. A second folder with the same
// name is told apart by its parent ("Photos (Ana)").
async function addSetupFolder() {
  const path = await pickFolder();
  if (!path) return;
  const known = defaultFolderIndex(path);
  if (known >= 0) {
    document.querySelectorAll("#setup-folders input")[known].checked = true;
    return renderSetup();
  }
  let label = folderName(path);
  let clash = folderClash(setupFolders, label, path);
  const parent = path.split(/[\\/]/).filter(Boolean).slice(-2, -1)[0];
  if (clash && parent && !folderClash(setupFolders, `${label} (${parent})`, path)) {
    label = `${label} (${parent})`;
    clash = null;
  }
  if (clash) return uiAlert(clash, t("add_folder"));
  setupFolders.push({ label, path });
  const card = el("label", "folder-card custom");
  const top = el("span", "folder-card-top");
  const box = el("input");
  box.type = "checkbox";
  box.checked = true;
  top.append(document.querySelector("#setup-folders svg").cloneNode(true), box);
  card.append(top, el("span", "folder-card-name", label), el("span", "folder-card-meta"));
  card.title = path;
  document.getElementById("add-folder").before(card);
  renderSetup();
}

// Passphrase step's Continue: erase if asked, open the drive, set it up, then step 4.
async function finishSetup(sel) {
  const { passphrase, error } = chosenPassphrase(sel);
  if (error) return uiAlert(error);
  const continuing = continuingOnDrive(sel);
  const erase = eraseOption.checked;
  if (
    erase &&
    !(await uiConfirm(t("erase_confirm", { name: `${driveName(sel.device)} (${sel.device.size})` }), t("erase_drive"), {
      confirmText: t("erase_drive"),
      danger: true,
      focusCancel: true,
    }))
  )
    return;
  const label = document.getElementById("setup-name").value.trim() || null;
  const remember_passphrase = document.getElementById("remember-passphrase").checked;
  const paranoid_mode = !remember_passphrase;
  const before = currentStatus?.config || {};
  const post = (path, body) =>
    fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  let mountPath = erase ? null : sel.mountpoint || null;
  let devnode = sel.partition.path;
  try {
    if (erase) {
      showLoadingOverlay(t("erasing_drive"));
      const res = await post("/drives/format", { devnode, label });
      if (!res.ok) return uiAlert(formatErrorMessage(await res.text(), true), t("format_failed"));
      showLoadingOverlay(t("refreshing_device_list"));
      await fetchDevices();
      if (sel.partition._wholeDisk) devnode = deviceList.find((d) => d.path === devnode)?.partitions?.[0]?.path || devnode;
    }
    if (!mountPath) {
      showLoadingOverlay(t("opening_drive"));
      const res = await post("/drives/mount", { devnode });
      if (!res.ok) return uiAlert(formatErrorMessage(await res.text(), false), t("couldn_t_open_the_drive"));
      mountPath = (await res.json()).mount_path;
    }
    showLoadingOverlay(t("setting_up_drive"));
    const res = await postDriveSetup({
      mount_path: mountPath,
      label,
      backup_sources: setupSources(),
      passphrase,
      remember_passphrase,
      paranoid_mode,
      ...(newBackupMount && mountPath === newBackupMount ? { new_instance: true } : {}),
    }, !continuing);
    if (!res) return;
    if (res.separate) return askNewPassphrase(mountPath);
    if (!res.ok) return uiAlert(formatErrorMessage(await res.text(), false), t("setup_failed"));
    const data = await res.json();
    clearPassphraseFields("passphrase", "passphrase-confirm");
    pickedInstanceId = data.drive_id;
    setupStep = 3;
    // Drive setup stores the choice but only saving settings deletes the passphrases other
    // backups kept, so "Ask every time" really applies to all of them.
    if (before.remember_passphrase !== remember_passphrase || before.paranoid_mode !== paranoid_mode)
      await saveConfig({ remember_passphrase, paranoid_mode });
    await fetchStatus();
    if (!data.existing && !data.joined)
      openSaveStep(passphrase, { drive: driveName(sel.device), erased: erase, label });
    showHandoverInfo(data);
  } catch (err) {
    console.error(err);
    uiAlert(t("setup_failed_check_your_connec"));
  } finally {
    hideLoadingOverlay();
    renderSetup();
  }
}

// Settings forms are filled from the saved config once, and again after each save, never
// on the regular status refresh (that would throw away what the user is typing).
let configFormsFilled = false;

function syncConfigUI(status) {
  if (!status?.config || configFormsFilled) return;
  configFormsFilled = true;
  const config = status.config;
  const excludeField = document.getElementById("exclude-patterns");
  const includeField = document.getElementById("include-patterns");
  if (excludeField && Array.isArray(config.exclude_patterns)) {
    excludeField.value = config.exclude_patterns.join(", ");
  }
  if (includeField && Array.isArray(config.include_patterns)) {
    includeField.value = config.include_patterns.join(", ");
  }
  const quickVerify = document.getElementById("quick-verify");
  const autoBackup = document.getElementById("auto-backup");
  const deepVerify = document.getElementById("deep-verify");
  const reminderDays = document.getElementById("reminder-days");
  const backupIntervalHours = document.getElementById("backup-interval-hours");
  if (quickVerify) quickVerify.checked = !!config.quick_verify;
  const deleteOldest = document.getElementById("delete-oldest-when-full");
  if (deleteOldest) deleteOldest.checked = config.delete_oldest_when_full !== false;
  if (autoBackup) autoBackup.checked = !!config.auto_backup_on_insert;
  if (deepVerify) deepVerify.checked = !!config.deep_verify;
  if (reminderDays) reminderDays.value = config.reminder_days ?? 7;
  if (backupIntervalHours) backupIntervalHours.value = config.backup_interval_hours ?? 0;
  const settingsRemember = document.getElementById("settings-remember");
  const settingsAsk = document.getElementById("settings-ask");
  if (settingsRemember) settingsRemember.checked = !!config.remember_passphrase;
  if (settingsAsk) settingsAsk.checked = !config.remember_passphrase;
  const retention = config.retention || {};
  const retentionEnabled = document.getElementById("retention-enabled");
  if (retentionEnabled) retentionEnabled.checked = !!retention.enabled;
  ["keep_last", "keep_daily", "keep_weekly", "keep_monthly", "keep_yearly"].forEach((key) => {
    const input = document.getElementById(key.replace("_", "-"));
    if (input) input.value = retention[key] ?? 0;
  });
}

const MIN_PASSPHRASE_LENGTH = 8;
const COMMON_PASSPHRASE_WORDS = [
  "password",
  "123456",
  "qwerty",
  "letmein",
  "welcome",
  "admin",
  "iloveyou",
  "dragon",
  "monkey",
  "football",
  "abc123",
];

// Simple heuristic: length + character variety, with a penalty for common words.
// No library, just plain rules so the label stays easy to explain ("too short",
// "easy to guess", "weak", "okay", "strong").
function passphraseStrength(value) {
  if (!value) return { score: 0, label: "" };
  const lower = value.toLowerCase();
  const tooShort = value.length < MIN_PASSPHRASE_LENGTH;
  const hasCommonWord = COMMON_PASSPHRASE_WORDS.some((word) => lower.includes(word));

  let variety = 0;
  if (/[a-z]/.test(value)) variety++;
  if (/[A-Z]/.test(value)) variety++;
  if (/[0-9]/.test(value)) variety++;
  if (/[^a-zA-Z0-9]/.test(value)) variety++;
  const wordCount = value.split(/[\s-_]+/).filter(Boolean).length;

  if (tooShort) {
    return { score: 1, label: t("too_short") };
  }
  if (hasCommonWord) {
    return { score: 1, label: t("easy_to_guess") };
  }
  const long = value.length >= 20 || wordCount >= 4;
  const decent = value.length >= 12 || variety >= 3;
  if (long && (variety >= 2 || wordCount >= 4)) {
    return { score: 3, label: t("strong") };
  }
  if (decent) {
    return { score: 2, label: t("okay") };
  }
  return { score: 1, label: t("weak") };
}

function updatePassphraseMeter(inputId, barId, labelId) {
  const input = document.getElementById(inputId);
  const bar = document.getElementById(barId);
  const label = document.getElementById(labelId);
  if (!input || !bar || !label) return;
  const { score, label: text } = passphraseStrength(input.value);
  const pct = [0, 33, 66, 100][score] ?? 0;
  bar.style.width = `${pct}%`;
  label.textContent = input.value ? text : "";
  label.classList.remove("weak", "okay", "strong");
  bar.classList.remove("weak", "okay", "strong");
  if (score <= 1 && input.value) {
    label.classList.add("weak");
    bar.classList.add("weak");
  }
  if (score === 2) {
    label.classList.add("okay");
    bar.classList.add("okay");
  }
  if (score === 3) {
    label.classList.add("strong");
    bar.classList.add("strong");
  }
}

function wirePassphraseMeter(inputId, barId, labelId) {
  const input = document.getElementById(inputId);
  if (!input) return;
  input.addEventListener("input", () => updatePassphraseMeter(inputId, barId, labelId));
}

function wirePassphraseToggles() {
  document.querySelectorAll(".password-toggle").forEach((btn) => {
    btn.addEventListener("click", () => {
      const targetId = btn.dataset.toggleFor;
      const input = document.getElementById(targetId);
      if (!input) return;
      const showing = input.type === "text";
      input.type = showing ? "password" : "text";
      btn.textContent = showing ? t("show") : t("hide");
      btn.setAttribute("aria-label", showing ? t("show_passphrase") : t("hide_passphrase"));
    });
  });
}

function clearPassphraseFields(...ids) {
  ids.forEach((id) => {
    const el = document.getElementById(id);
    if (el) el.value = "";
  });
}

// Check before creating a new passphrase: an error message, or null when it is OK.
function checkNewPassphrase(passphrase, confirm) {
  if (!passphrase || passphrase.length < MIN_PASSPHRASE_LENGTH) {
    return t("passphrase_too_short", { n: MIN_PASSPHRASE_LENGTH });
  }
  if (passphrase !== confirm) {
    return t("passphrases_do_not_match");
  }
  return null;
}

function updateSetupSummary(status) {
  const summary = document.getElementById("setup-summary");
  summary.innerHTML = "";
  const sources = setupSources();
  const remember = !!document.getElementById("remember-passphrase")?.checked;
  const auto = !!status?.config?.auto_backup_on_insert && remember;
  const summaryItems = [
    t("aegis_backs_up", { folders: sources.map(shownLabel).join(", ") || t("nothing_yet_add_folders") }),
    auto
      ? t("backups_start_by_themselves_wh")
      : t("plug_in_the_drive_and_click_ba"),
    remember
      ? t("your_passphrase_is_remembered")
      : t("aegis_asks_for_your_passphrase"),
    t("to_get_files_back_use_restore"),
  ];
  summaryItems.forEach((item) => {
    const li = document.createElement("li");
    li.textContent = item;
    summary.appendChild(li);
  });
}

// Folder chips (Edit folders): name · location, rename (✎) and remove (×).
function renderFolderChips(listEl, list, rerender) {
  if (!listEl) return;
  listEl.innerHTML = "";
  list.forEach((item, index) => {
    const li = document.createElement("li");
    li.className = "chip";
    const span = document.createElement("span");
    span.className = "chip-text";
    span.textContent = `${item.label} · ${item.path}`;
    span.title = item.path;
    const renameBtn = document.createElement("button");
    renameBtn.type = "button";
    renameBtn.className = "chip-remove chip-rename";
    renameBtn.textContent = "✎";
    renameBtn.title = t("rename");
    renameBtn.setAttribute("aria-label", t("rename_name", { name: item.label }));
    renameBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      const input = document.createElement("input");
      input.type = "text";
      input.className = "chip-input";
      input.value = item.label;
      input.setAttribute("aria-label", t("new_name_for", { name: item.label }));
      let done = false;
      const finish = (save) => {
        if (done) return;
        done = true;
        const name = input.value.trim();
        if (save && name && name !== item.label) {
          const clash = folderClash(list, name, null, item);
          if (clash) uiAlert(clash, t("rename_folder"));
          else item.label = name;
        }
        rerender();
      };
      input.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          finish(true);
        } else if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          finish(false);
        }
      });
      input.addEventListener("blur", () => finish(true));
      span.replaceWith(input);
      renameBtn.remove();
      input.focus();
      input.select();
    });
    const removeBtn = document.createElement("button");
    removeBtn.type = "button";
    removeBtn.className = "chip-remove";
    removeBtn.setAttribute("aria-label", t("remove_name", { name: item.label }));
    removeBtn.textContent = "×";
    removeBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      list.splice(index, 1);
      rerender();
    });
    li.appendChild(span);
    li.appendChild(renameBtn);
    li.appendChild(removeBtn);
    listEl.appendChild(li);
  });
}

// Why a folder can't be added (or renamed) to `list`, or null. Default folders count as taken.
function folderClash(list, label, path, skip) {
  const norm = (p) => (p || "").trim().replace(/[\\/]+$/, "");
  const taken = [...DEFAULT_SOURCES, ...list].filter((s) => s !== skip);
  if (path && taken.some((s) => norm(s.path) === norm(path))) return t("that_folder_is_already_in_the");
  if (taken.some((s) => s.label.toLowerCase() === label.toLowerCase()))
    return t("folder_name_taken", { name: label });
  return null;
}

function splitList(id) {
  return (document.getElementById(id)?.value || "")
    .split(",")
    .map((v) => v.trim())
    .filter(Boolean);
}

// Blank or invalid number field: leave the saved value as it is.
function numberField(id) {
  const raw = document.getElementById(id)?.value ?? "";
  const n = parseInt(raw, 10);
  return raw.trim() === "" || Number.isNaN(n) || n < 0 ? undefined : n;
}

function settingsPayload() {
  const remember = !!document.getElementById("settings-remember")?.checked;
  return {
    exclude_patterns: splitList("exclude-patterns"),
    quick_verify: document.getElementById("quick-verify").checked,
    delete_oldest_when_full: document.getElementById("delete-oldest-when-full").checked,
    auto_backup_on_insert: document.getElementById("auto-backup").checked,
    remember_passphrase: remember,
    paranoid_mode: !remember,
    reminder_days: numberField("reminder-days"),
    backup_interval_hours: numberField("backup-interval-hours"),
  };
}

function advancedPayload() {
  const saved = currentStatus?.config?.retention || {};
  const keep = (id, key) => numberField(id) ?? saved[key] ?? 0;
  return {
    include_patterns: splitList("include-patterns"),
    deep_verify: document.getElementById("deep-verify").checked,
    retention: {
      enabled: document.getElementById("retention-enabled").checked,
      keep_last: keep("keep-last", "keep_last"),
      keep_daily: keep("keep-daily", "keep_daily"),
      keep_weekly: keep("keep-weekly", "keep_weekly"),
      keep_monthly: keep("keep-monthly", "keep_monthly"),
      keep_yearly: keep("keep-yearly", "keep_yearly"),
      min_snapshots: saved.min_snapshots ?? 3,
    },
  };
}

// Saves only the given settings; the agent keeps everything else. Returns true on success.
async function saveConfig(payload, savedNoteId) {
  try {
    const res = await fetch(`${API}/config`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!res.ok) {
      uiAlert((await res.text()).trim() || t("couldn_t_save_settings_please"));
      return false;
    }
    currentStatus = await res.json();
    if (currentStatus.config?.paranoid_mode) sessionPassphrase = restoreOnlyPass = null;
    configFormsFilled = false;
    renderStatus(currentStatus);
    const note = savedNoteId && document.getElementById(savedNoteId);
    if (note) {
      note.textContent = t("saved");
      setTimeout(() => { note.textContent = ""; }, 4000);
    }
    return true;
  } catch (_) {
    uiAlert(t("agent_offline"));
    return false;
  }
}

// After "Add backup" opened a backup that other computers already use (e.g. a handover):
// show their folders so the user can pick the matching ones on this computer.
function showHandoverInfo(data) {
  if (data?.joined) {
    const name = (currentStatus?.trusted_drives || []).find((d) => d.drive_id === data.drive_id)?.label || t("your_backup");
    // Back up right away, so the added folders are in a backup.
    startBackup(data.drive_id);
    const added = data.added_folders || [];
    uiAlert(
      added.length
        ? t("joined_body", { name, folders: added.map((f) => `• ${f}`).join("\n") })
        : t("joined_nothing_added", { name }),
      t("added_to_an_existing_backup")
    );
    return;
  }
  if (!data?.existing || !(data.previous_computers || []).length) return;
  const lines = data.previous_computers.map(
    (c) =>
      `• ${t("computer_last_backup", { host: c.host || t("unknown_computer"), date: new Date(c.last_backup).toLocaleDateString(LANG) })}:\n    ` +
      c.folders.join("\n    ")
  );
  uiAlert(
    t("handover_body", { folders: lines.join("\n") }),
    t("continuing_an_existing_backup")
  );
}

// POST /drives/setup. If the drive already has backups that this passphrase doesn't open,
// ask before creating a separate one, so a typo never silently starts a new backup.
// Returns null if the user declined.
// `resend` false: a yes to "separate backup?" returns { separate: true } without sending, so
// the caller can ask for a new passphrase first.
async function postDriveSetup(payload, resend = true) {
  const send = (p) =>
    fetch(`${API}/drives/setup`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(p),
    });
  const res = await send(payload);
  if (res.status !== 409) return res;
  hideLoadingOverlay();
  const ok = await uiConfirm(
    t("separate_backup_body"),
    t("create_a_separate_backup"),
    { confirmText: t("create_separate_backup"), focusCancel: true }
  );
  if (!ok) return null;
  if (!resend) return { separate: true };
  showLoadingOverlay(t("setting_up_drive"));
  return send({ ...payload, new_instance: true });
}

function formatErrorMessage(detail, forFormat) {
  const lower = (detail || "").toLowerCase();
  if (lower.includes("authorization") || lower.includes("not authorized")) {
    return t("aegis_needs_your_computer_s_pa");
  }
  return detail && detail.trim() ? detail.trim() : (forFormat ? t("formatting_failed") : t("something_went_wrong_please_tr"));
}

// Backups on the plugged-in drive that could start now (set up here, not already running).
function idleConnectedBackups(status = currentStatus) {
  const running = status?.running_drive_ids || [];
  const trusted = status?.trusted_drives || [];
  return (status?.drive?.instance_ids || []).filter(
    (id) => trusted.some((d) => d.drive_id === id) && !running.includes(id)
  );
}

// One backup (from its card), or every idle backup on the plugged-in drive. Backups on the
// same drive run one after another; the agent queues them.
async function startBackup(driveId) {
  const ids = typeof driveId === "string" ? [driveId] : idleConnectedBackups();
  if (!ids.length) {
    uiAlert(t("connect_your_aegis_drive_first"));
    return;
  }
  if (!currentStatus?.restic_available) {
    uiAlert(t("aegis_is_missing_a_part_it_nee"));
    return;
  }
  for (const id of ids) {
    const name = (currentStatus?.trusted_drives || []).find((d) => d.drive_id === id)?.label || t("this_backup");
    const result = await postWithPassphrase(
      "/backup/run",
      { drive_id: id },
      ids.length > 1 || typeof driveId === "string"
        ? t("enter_passphrase_for", { name })
        : t("enter_your_passphrase_to_start"),
      { verifies: false }
    );
    if (!result) return;
    if (!result.res.ok) {
      uiAlert(result.detail || t("couldn_t_start_the_backup_plea"), t("backup_not_started"));
    }
  }
}

// "Check that restore works": the agent gets a few files back into a temp folder, compares them
// with the originals and answers when done; the card and the setup list show the result from the
// status. `passphrase`: the one setup just chose (else the remembered one, or it is asked for).
// `say`: also tell the outcome in a message.
async function checkRestore(driveId, { passphrase = null, say = true } = {}) {
  const title = t("check_restore_works");
  let out;
  try {
    if (passphrase) {
      const res = await fetch(`${API}/restore/test`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ drive_id: driveId, passphrase }),
      });
      out = { res, detail: res.ok ? "" : (await res.text()).trim() };
    } else {
      out = await postWithPassphrase("/restore/test", { drive_id: driveId }, t("enter_your_passphrase"));
    }
    if (!out) return;
    if (!out.res.ok) {
      uiAlert(out.detail || t("could_not_read_backups_from_th"), title);
      return;
    }
    const { result, skipped } = await out.res.json();
    if (!say) return;
    if (skipped === "changed") uiAlert(t("restore_check_changed"), title);
    else if (skipped === "stopped") uiAlert(t("restore_check_stopped"), title);
    else if (!result) uiAlert(t("restore_check_nothing"), title);
    else if (result.ok) uiAlert(t("your_backup_works_body"), t("your_backup_works"));
    else uiAlert(t("restore_test_failed_body"), t("restore_test_failed"));
  } catch (_) {
    uiAlert(t("could_not_read_backups_from_th"), title);
  }
}

async function loadSnapshots() {
  if (!currentStatus?.drive?.drive_id) {
    uiAlert(t("connect_your_aegis_drive_to_se"));
    return;
  }
  if (!currentStatus?.restic_available) {
    uiAlert(t("aegis_is_missing_a_part_it_nee"));
    return;
  }
  const result = await postWithPassphrase(
    "/snapshots",
    { drive_id: currentStatus.drive.drive_id },
    t("enter_your_passphrase_to_see_y")
  );
  if (!result) return;
  if (!result.res.ok) {
    uiAlert(result.detail || t("couldn_t_load_your_backups_ple"));
    return;
  }

  const data = await result.res.json();
  const list = document.getElementById("snapshot-list");
  list.innerHTML = "";
  browseTreeReset();
  if (!data.snapshots || data.snapshots.length === 0) {
    const empty = document.createElement("p");
    empty.className = "muted";
    empty.textContent = t("no_backups_on_this_drive_yet");
    list.appendChild(empty);
    return;
  }
  // Newest first: that's almost always the one people want.
  data.snapshots.sort((a, b) => (b.time || "").localeCompare(a.time || ""));
  const severalComputers = new Set(data.snapshots.map((s) => s.hostname)).size > 1;
  data.snapshots.forEach((snap) => {
    const item = document.createElement("div");
    item.className = "snapshot-item";
    const label = document.createElement("label");
    const radio = document.createElement("input");
    radio.type = "radio";
    radio.name = "snapshot";
    radio.value = snap.id;
    radio.addEventListener("change", () => {
      fetchSnapshotStats(snap.id);
      loadBrowseTree(snap.id);
    });
    label.appendChild(radio);
    const span = document.createElement("span");
    span.textContent = t("backup_from", { date: new Date(snap.time).toLocaleString(LANG) }) +
      (severalComputers && snap.hostname ? ` · ${t("computer_name", { name: snap.hostname })}` : "");
    label.appendChild(span);
    item.appendChild(label);
    list.appendChild(item);
  });
}

// Paths (as returned by the browse API) the user has checked for a selective restore.
let browseSelectedPaths = new Set();
let browseSnapshotId = null;

function browseTreeReset() {
  browseSelectedPaths = new Set();
  browseSnapshotId = null;
  const tree = document.getElementById("browse-tree");
  if (tree) tree.innerHTML = "";
  const section = document.getElementById("browse-section");
  if (section) section.classList.add("hidden");
}

async function fetchBrowseEntries(snapshotId, path) {
  const result = await postWithPassphrase(
    "/snapshots/browse",
    { drive_id: currentStatus.drive.drive_id, snapshot_id: snapshotId, path: path || null },
    t("enter_your_passphrase_to_brows")
  );
  if (!result) return null;
  if (!result.res.ok) {
    uiAlert(result.detail || t("couldn_t_read_the_contents_of"));
    return null;
  }
  return (await result.res.json()).entries;
}

async function loadBrowseTree(snapshotId) {
  browseSelectedPaths = new Set();
  browseSnapshotId = snapshotId;
  const tree = document.getElementById("browse-tree");
  const section = document.getElementById("browse-section");
  if (!tree || !section) return;
  section.classList.remove("hidden");
  await loadBrowseChildren(null, tree);
}

async function loadBrowseChildren(path, listEl) {
  listEl.innerHTML = "";
  const loading = document.createElement("li");
  loading.className = "muted";
  loading.textContent = t("loading");
  listEl.appendChild(loading);
  const entries = await fetchBrowseEntries(browseSnapshotId, path);
  listEl.innerHTML = "";
  if (!entries) return;
  if (entries.length === 0) {
    const empty = document.createElement("li");
    empty.className = "muted";
    empty.textContent = t("nothing_here");
    listEl.appendChild(empty);
    return;
  }
  entries.forEach((entry) => listEl.appendChild(buildBrowseNode(entry)));
}

function buildBrowseNode(entry) {
  const li = document.createElement("li");
  li.className = "browse-node";
  const row = document.createElement("div");
  row.className = "browse-row";
  const isDir = entry.type === "dir";

  let toggle = null;
  if (isDir) {
    toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "browse-toggle";
    toggle.setAttribute("aria-expanded", "false");
    toggle.textContent = "▸";
    toggle.setAttribute("aria-label", t("show_contents_of", { name: entry.name }));
    row.appendChild(toggle);
  } else {
    const spacer = document.createElement("span");
    spacer.className = "browse-toggle-spacer";
    row.appendChild(spacer);
  }

  const checkboxId = `browse-cb-${Math.random().toString(36).slice(2)}`;
  const checkbox = document.createElement("input");
  checkbox.type = "checkbox";
  checkbox.id = checkboxId;
  checkbox.addEventListener("change", () => {
    if (checkbox.checked) browseSelectedPaths.add(entry.path);
    else browseSelectedPaths.delete(entry.path);
  });
  row.appendChild(checkbox);

  const label = document.createElement("label");
  label.htmlFor = checkboxId;
  label.textContent = entry.name;
  row.appendChild(label);

  if (!isDir && typeof entry.size === "number") {
    const size = document.createElement("span");
    size.className = "muted browse-size";
    size.textContent = formatBytes(entry.size);
    row.appendChild(size);
  }

  li.appendChild(row);

  if (isDir) {
    const childList = document.createElement("ul");
    childList.className = "browse-list browse-children hidden";
    li.appendChild(childList);
    let loaded = false;
    toggle.addEventListener("click", async () => {
      const expanded = toggle.getAttribute("aria-expanded") === "true";
      if (expanded) {
        toggle.setAttribute("aria-expanded", "false");
        toggle.textContent = "▸";
        childList.classList.add("hidden");
        return;
      }
      toggle.setAttribute("aria-expanded", "true");
      toggle.textContent = "▾";
      childList.classList.remove("hidden");
      if (!loaded) {
        loaded = true;
        await loadBrowseChildren(entry.path, childList);
      }
    });
  }

  return li;
}

async function runRestore(includePaths, confirmMessage) {
  const selected = document.querySelector("input[name='snapshot']:checked");
  if (!selected) {
    uiAlert(t("select_a_backup_first"));
    return;
  }
  if (!currentStatus?.restic_available) {
    uiAlert(t("aegis_is_missing_a_part_it_nee"));
    return;
  }
  const target = document.getElementById("restore-target").value;
  if (!target) {
    uiAlert(t("choose_a_restore_folder"));
    return;
  }
  if (!(await uiConfirm(confirmMessage, t("restore_files")))) {
    return;
  }

  showLoadingOverlay(t("restoring_your_files_this_can"));
  const stop = document.getElementById("loading-cancel");
  stop?.classList.remove("hidden");
  try {
    const result = await postWithPassphrase(
      "/restore",
      {
        drive_id: currentStatus.drive.drive_id,
        snapshot_id: selected.value,
        target_path: target,
        include_paths: includePaths,
      },
      t("enter_your_passphrase_to_resto")
    );
    hideLoadingOverlay();
    if (!result) return;
    if (!result.res.ok) {
      uiAlert(
        result.detail || t("restore_failed_please_try_agai"),
        result.res.status === 409 ? t("restore_stopped") : t("restore_failed")
      );
      return;
    }
  } catch (_) {
    hideLoadingOverlay();
    uiAlert(t("agent_offline"), t("restore_failed"));
    return;
  } finally {
    stop?.classList.add("hidden");
  }
  await uiAlert(t("restore_done", { folder: target }), t("restore_complete"));
  openFolderPath(target);
}

function restoreSnapshot() {
  return runRestore([], t("restore_all_files_to_a_new_fol"));
}

function restoreSelected() {
  if (browseSelectedPaths.size === 0) {
    uiAlert(t("check_at_least_one_file_or_fol"));
    return;
  }
  return runRestore(
    Array.from(browseSelectedPaths),
    t("restore_the_checked_files_to_a")
  );
}

async function fetchSnapshotStats(snapshotId) {
  if (!snapshotId) return;
  const summary = document.getElementById("snapshot-summary");
  summary.textContent = t("loading_backup_details");

  const result = await postWithPassphrase(
    "/snapshots/stats",
    { drive_id: currentStatus.drive.drive_id, snapshot_id: snapshotId },
    t("enter_your_passphrase_to_view")
  );
  if (!result || !result.res.ok) {
    summary.textContent = t("couldn_t_load_backup_details");
    return;
  }

  const stats = await result.res.json();
  summary.textContent = t("files_size", { files: stats.total_file_count.toLocaleString(LANG), size: formatBytes(stats.total_size) });
}

function formatBytes(bytes) {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  return `${value.toFixed(1)} ${units[idx]}`;
}

async function ejectDrive() {
  if (!currentStatus?.drive?.mount_path) {
    uiAlert(t("no_drive_to_eject"));
    return;
  }
  if (!(await uiConfirm(t("eject_the_drive_now"), t("eject_drive")))) return;
  const res = await fetch(`${API}/drives/eject`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ mount_path: currentStatus.drive.mount_path }),
  });
  if (res.ok) {
    showToast(t("it_s_now_safe_to_unplug_the_dr"));
  } else {
    uiAlert((await res.text()).trim() || t("couldn_t_eject_the_drive_pleas"));
  }
}

async function exportRecoveryKit(driveId, destination) {
  if (!driveId) {
    uiAlert(t("plug_in_your_aegis_drive_first"));
    return;
  }
  if (!destination) {
    uiAlert(t("choose_a_folder_to_save_the_dr"));
    return;
  }
  const res = await fetch(`${API}/recovery-kit`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      drive_id: driveId,
      destination_dir: destination,
    }),
  });
  if (res.ok) {
    showToast(t("drive_details_saved_keep_them"));
  } else {
    uiAlert(t("couldn_t_save_the_drive_detail"));
  }
}

// Short in-app confirmation. (Backup results come as desktop notifications from Aegis itself.)
let toastTimer = null;
function showToast(message) {
  const toast = document.getElementById("toast");
  if (!toast) return;
  toast.textContent = message;
  toast.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.add("hidden"), 6000);
}

function setupListeners() {
  console.info("[init] setupListeners called");
  [
    ["settings-btn", "settings"],
    ["open-advanced", "advanced"],
    ["home-btn", "dashboard"],
  ].forEach(([id, view]) => document.getElementById(id).addEventListener("click", () => showView(view)));
  ["add-backup-btn", "home-empty-add"].forEach((id) => document.getElementById(id).addEventListener("click", openSetup));
  document.getElementById("setup-next").addEventListener("click", setupNext);
  document.getElementById("found-restore").addEventListener("click", () => continueBackupHere(true));
  document.getElementById("found-continue").addEventListener("click", () => continueBackupHere());
  document.getElementById("found-new").addEventListener("click", startNewBackupHere);
  document.getElementById("found-not-now").addEventListener("click", () => {
    leaveDriveFound();
    showView("dashboard");
  });
  document.getElementById("setup-back").addEventListener("click", setupBack);
  document.getElementById("setup-erase-link").addEventListener("click", showErase);
  document.getElementById("add-folder").addEventListener("click", addSetupFolder);
  document.getElementById("setup-folders").addEventListener("change", renderSetup);
  [eraseOption, erasePhrase].forEach((input) => input.addEventListener("input", renderSetup));

  wirePassphraseToggles();
  wirePassphraseMeter("passphrase", "passphrase-meter-bar", "passphrase-meter-label");

  document.getElementById("edit-folders-add-custom").addEventListener("click", () =>
    addCustomFolder(editFoldersCustomSources, "edit-folders-custom-label", "edit-folders-custom-path", renderEditFoldersCustomList)
  );
  // Browse… fills in the location (and the name, if empty); Add adds it.
  document.getElementById("edit-folders-browse").addEventListener("click", async () => {
    const path = await pickFolder();
    if (!path) return;
    document.getElementById("edit-folders-custom-path").value = path;
    const labelEl = document.getElementById("edit-folders-custom-label");
    if (!labelEl.value.trim()) labelEl.value = folderName(path);
    document.getElementById("edit-folders-add-custom").focus();
  });
  [
    ["restore-browse", "restore-target"],
    ["recovery-browse", "recovery-destination"],
  ].forEach(([buttonId, inputId]) => {
    document.getElementById(buttonId).addEventListener("click", async () => {
      const path = await pickFolder();
      if (path) document.getElementById(inputId).value = path;
    });
  });

  document.getElementById("eject-drive").addEventListener("click", () =>
    withBusy("eject-drive", t("ejecting"), ejectDrive)
  );

  document.getElementById("load-snapshots").addEventListener("click", () =>
    withBusy("load-snapshots", t("loading_backups"), loadSnapshots)
  );
  document.getElementById("restore-check").addEventListener("click", () =>
    withBusy("restore-check", t("checking_restore"), () => checkRestore(restoreOnlyId))
  );
  document.getElementById("restore-run").addEventListener("click", restoreSnapshot);
  document.getElementById("restore-selected-run").addEventListener("click", restoreSelected);

  document.getElementById("save-settings").addEventListener("click", () =>
    withBusy("save-settings", t("saving"), () => saveConfig(settingsPayload(), "settings-saved"))
  );
  initAutostartToggle();
  document.getElementById("save-advanced").addEventListener("click", () =>
    withBusy("save-advanced", t("saving"), () => saveConfig(advancedPayload(), "advanced-saved"))
  );
  document.getElementById("export-recovery").addEventListener("click", () =>
    withBusy("export-recovery", t("saving"), () =>
      exportRecoveryKit(currentStatus?.drive?.drive_id, document.getElementById("recovery-destination").value.trim())
    )
  );

  const remember = document.getElementById("remember-passphrase");
  remember.addEventListener("change", () => {
    if (!remember.checked) sessionPassphrase = restoreOnlyPass = null;
  });

  document.getElementById("loading-cancel").addEventListener("click", () => {
    fetch(`${API}/restore/cancel`, { method: "POST" }).catch(() => {});
  });

  modalConfirm.addEventListener("click", confirmModal);
  modalCancel.addEventListener("click", () => {
    if (modalMode === "confirm") {
      closeModal(false);
    } else {
      closeModal(null);
    }
  });
  modalOverlay.addEventListener("click", (event) => {
    if (event.target === modalOverlay) {
      closeModal(null);
    }
  });
  modalOverlay.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      closeModal(modalMode === "confirm" ? false : null);
      return;
    }
    trapModalTab(event);
  });
  // Enter in a dialog field confirms. preventDefault so the same key press can't also
  // activate the button that focus returns to.
  ["modal-passphrase", "modal-discontinue-input", "modal-rename-input"].forEach((id) => {
    document.getElementById(id)?.addEventListener("keydown", (event) => {
      if (event.key !== "Enter") return;
      event.preventDefault();
      confirmModal();
    });
  });

  const editFoldersCancel = document.getElementById("edit-folders-cancel");
  const editFoldersSave = document.getElementById("edit-folders-save");
  if (editFoldersCancel) {
    editFoldersCancel.addEventListener("click", closeEditFoldersModal);
  }
  if (editFoldersSave) {
    editFoldersSave.addEventListener("click", () => withBusy("edit-folders-save", t("saving"), saveEditFolders));
  }
  const editFoldersOverlay = document.getElementById("edit-folders-overlay");
  if (editFoldersOverlay) {
    editFoldersOverlay.addEventListener("click", (event) => {
      if (event.target === editFoldersOverlay) closeEditFoldersModal();
    });
    editFoldersOverlay.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        closeEditFoldersModal();
        return;
      }
      if (event.key !== "Tab") return;
      const card = editFoldersOverlay.querySelector(".modal-card");
      if (!card) return;
      const focusable = Array.from(
        card.querySelectorAll('button, input, [href], select, textarea, [tabindex]:not([tabindex="-1"])')
      ).filter((el) => !el.disabled && el.offsetParent !== null);
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    });
  }
}

setupListeners();
console.info("[init] app.js loaded");
(() => {
  const toggle = document.getElementById("devtools-toggle");
  const invoke = window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke;
  if (!toggle || typeof invoke !== "function") return;
  invoke("is_dev_build")
    .then((isDev) => {
      console.info("[devtools] is_dev_build", isDev);
      if (isDev) {
        toggle.classList.remove("hidden");
        toggle.addEventListener("click", (event) => {
          event.preventDefault();
          invoke("toggle_devtools");
        });
      }
    })
    .catch((err) => {
      console.error("[devtools] failed", err);
    });
})();
stringsReady.then(() => {
  const view = sessionStorage.getItem("aegis-view");
  if (view) {
    sessionStorage.removeItem("aegis-view");
    showView(view);
  }
  fetchStatus();
  fetchDevices();
  fetchPreflight();
  setInterval(fetchStatus, 1500);
  setInterval(fetchDevices, 1500);
  setInterval(fetchPreflight, 5000);
});

// Language: saved right away; the page reloads to show every text in the new language.
(() => {
  const select = document.getElementById("language");
  if (!select) return;
  stringsReady.then(async () => {
    for (const { code, name } of LANGUAGES) {
      // Names come from volunteers' files: set as text only.
      const option = document.createElement("option");
      option.value = code;
      option.textContent = name;
      // A file without its own name sends the code: let the browser name it ("sv" -> "Svenska").
      if (name === code) {
        try {
          const own = new Intl.DisplayNames([code], { type: "language" }).of(code) || code;
          option.textContent = own.charAt(0).toLocaleUpperCase(code) + own.slice(1);
        } catch (_) {
          /* keeps the code */
        }
      }
      select.appendChild(option);
    }
    try {
      const res = await fetch(`${API}/status`);
      if (res.ok) select.value = (await res.json()).config?.language || "system";
    } catch (_) {
      /* stays on "system" */
    }
  });
  select.addEventListener("change", async () => {
    try {
      const res = await fetch(`${API}/config`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ language: select.value }),
      });
      if (!res.ok) throw new Error(await res.text());
      sessionStorage.setItem("aegis-view", "settings");
      location.reload();
    } catch (_) {
      uiAlert(t("couldn_t_save_settings_please"));
    }
  });
})();

// "Start at login" lives in the desktop shell, not the agent config; applies immediately.
function initAutostartToggle() {
  const box = document.getElementById("autostart");
  const invoke = window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke;
  if (!box || !invoke) return;
  invoke("get_autostart").then((on) => (box.checked = !!on)).catch(() => {});
  box.addEventListener("change", () => {
    invoke("set_autostart", { enabled: box.checked }).catch(() => {
      box.checked = !box.checked;
      uiAlert(t("couldn_t_change_the_login_sett"));
    });
  });
}
