// One backup's options, opened from its ⋯ menu: Cleanup of old versions, Reminders and
// automatic backups, and Checks. Each change is saved at once, for that backup alone.
// Loaded after app.js, whose functions these use.

const optionsOverlay = document.getElementById("options-overlay");
let optionsDriveId = null;
// The backup's options as last saved, so quick changes in a row each build on the one before.
let optionsSaved = null;
let optionsOpener = null;
let optionsSavedTimer;
// Saves run one after another, so each builds on the one the agent confirmed before it.
let optionsQueue = Promise.resolve();

function openBackupOptions(d, pane, title) {
  optionsDriveId = d.drive_id;
  optionsSaved = JSON.parse(JSON.stringify(d.options || {}));
  optionsOpener = document.activeElement;
  document.getElementById("options-title").textContent = `${title} — ${d.label || t("this_backup")}`;
  optionsOverlay.querySelectorAll(".options-pane").forEach((p) => p.classList.toggle("hidden", p.dataset.pane !== pane));
  optionsOverlay.querySelectorAll("[data-option]").forEach((input) => {
    const [key, sub] = input.dataset.option.split(".");
    const value = sub ? optionsSaved[key]?.[sub] : optionsSaved[key];
    if (input.type === "checkbox") input.checked = !!value;
    else if (input.type === "radio") input.checked = input.value === String(!!value);
    else input.value = value ? String(value) : "";
    input.removeAttribute("aria-invalid");
  });
  showAllZeroRule();
  for (const id of ["options-saved", "options-error", "opt-check-note"]) document.getElementById(id).textContent = "";
  renderThoroughCheck(currentStatus);
  optionsOverlay.classList.remove("hidden");
  setBackgroundInert(true);
  optionsOverlay.querySelector(`[data-pane="${pane}"] input`)?.focus();
}

function closeBackupOptions() {
  optionsOverlay.classList.add("hidden");
  optionsDriveId = null;
  setBackgroundInert(false);
  optionsOpener?.focus?.();
  optionsOpener = null;
}

// Saves the one option `input` shows. A number must be a whole number from 0 to the field's
// max; empty is 0 (off, or none kept for that period).
function saveBackupOption(input) {
  const error = document.getElementById("options-error");
  const [key, sub] = input.dataset.option.split(".");
  let value;
  if (input.type === "checkbox") value = input.checked;
  else if (input.type === "radio") value = input.value === "true";
  else {
    value = input.value.trim() === "" ? 0 : Number(input.value);
    // A number field holding something that isn't a number reads as empty: refuse that too.
    if (!Number.isInteger(value) || value < 0 || value > Number(input.max) || input.validity.badInput) {
      input.setAttribute("aria-invalid", "true");
      error.textContent = t("enter_a_number_up_to", { max: input.max });
      return;
    }
  }
  input.removeAttribute("aria-invalid");
  error.textContent = "";
  const driveId = optionsDriveId;
  const saved = optionsSaved;
  optionsQueue = optionsQueue.then(() => sendBackupOption(driveId, saved, key, sub, value));
}

// `saved` is the options of backup `driveId` as the agent last confirmed them: a cleanup number
// is sent with the rest of the cleanup rule taken from there.
async function sendBackupOption(driveId, saved, key, sub, value) {
  const error = document.getElementById("options-error");
  const here = () => driveId === optionsDriveId;
  const options = sub ? { [key]: { ...saved[key], [sub]: value } } : { [key]: value };
  try {
    const res = await fetch(`${API}/drives/update`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ drive_id: driveId, options }),
    });
    if (!res.ok) {
      // A request the agent couldn't read answers in programmer's words: never show those.
      const text = res.status === 400 || res.status === 422 ? "" : (await res.text()).trim();
      if (here()) error.textContent = text || t("couldn_t_save_settings_please");
      return;
    }
  } catch (_) {
    if (here()) error.textContent = t("agent_offline");
    return;
  }
  Object.assign(saved, options);
  if (!here()) return;
  showAllZeroRule();
  const note = document.getElementById("options-saved");
  note.textContent = t("settings_saved");
  clearTimeout(optionsSavedTimer);
  optionsSavedTimer = setTimeout(() => (note.textContent = ""), 4000);
  fetchStatus();
}

// Cleanup on with every number at 0: say that the 3 newest backups are what it keeps.
function showAllZeroRule() {
  const r = optionsSaved.retention || {};
  const allZero = ["keep_last", "keep_daily", "keep_weekly", "keep_monthly", "keep_yearly"].every((k) => !r[k]);
  document.getElementById("opt-keep-all-zero").classList.toggle("hidden", !(r.enabled && allZero));
}

// "Check this backup thoroughly": offered while its drive is plugged in and nothing else runs
// on it; shows progress while the agent checks, even when the dialog was closed and reopened.
function renderThoroughCheck(status) {
  if (!optionsDriveId || !status) return;
  const d = (status.trusted_drives || []).find((b) => b.drive_id === optionsDriveId);
  const running = (status.thorough_check_drive_ids || []).includes(optionsDriveId);
  const button = document.getElementById("opt-check-now");
  const wasFocused = document.activeElement === button;
  button.textContent = t(running ? "checking_backup_thoroughly" : "check_this_backup_thoroughly");
  button.disabled = running || !agentOnline || !status.restic_available || !d?.is_connected || driveBusy(d, status);
  document.getElementById("opt-check-progress").classList.toggle("hidden", !running);
  document.getElementById("opt-check-hint").classList.toggle("hidden", running || !!d?.is_connected);
  // A disabled button drops focus to the page behind: keep it in the dialog.
  if (wasFocused && button.disabled) document.getElementById("options-close").focus();
}

async function checkThoroughly() {
  const driveId = optionsDriveId;
  const note = document.getElementById("opt-check-note");
  note.textContent = "";
  renderThoroughCheck({ ...currentStatus, thorough_check_drive_ids: [driveId] });
  let out;
  try {
    out = await postWithPassphrase("/drives/check-thoroughly", { drive_id: driveId }, t("enter_your_passphrase"));
  } catch (_) {
    out = { res: { ok: false }, detail: t("agent_offline") };
  }
  await fetchStatus();
  if (!out) return renderThoroughCheck(currentStatus);
  let text = out.detail || t("could_not_read_backups_from_th");
  if (out.res.ok) {
    const { outcome } = await out.res.json();
    text = t({ ok: "thorough_check_ok", problem: "thorough_check_problem" }[outcome] || "restore_check_stopped");
  }
  if (driveId === optionsDriveId) note.textContent = text;
  else uiAlert(text, t("check_this_backup_thoroughly"));
}

// Forget for a backup opened with Get files back: nothing to type, nothing kept here.
async function forgetRestoreOnly(driveId) {
  const title = t("forget_this_drive_on_this_comp");
  if (!(await uiConfirm(t("forget_restore_only_body"), title, { confirmText: t("forget"), danger: true, focusCancel: true })))
    return;
  try {
    const res = await fetch(`${API}/drives/discontinue`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ drive_id: driveId, confirm_label: "" }),
    });
    if (!res.ok) return uiAlert((await res.text()).trim() || t("something_went_wrong_please_tr"), title);
  } catch (_) {
    return uiAlert(t("agent_offline"), title);
  }
  showView("dashboard");
  fetchStatus();
}

optionsOverlay.querySelectorAll("[data-option]").forEach((input) =>
  input.addEventListener("change", () => saveBackupOption(input))
);
document.getElementById("opt-check-now").addEventListener("click", checkThoroughly);
document.getElementById("options-close").addEventListener("click", closeBackupOptions);
optionsOverlay.addEventListener("click", (e) => {
  if (e.target === optionsOverlay) closeBackupOptions();
});
optionsOverlay.addEventListener("keydown", (e) => {
  if (e.key === "Escape") return closeBackupOptions();
  trapModalTab(e, optionsOverlay.querySelector(".modal-card"));
});
