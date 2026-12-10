// Save recovery passphrase… and Change passphrase…, from a backup's ⋯ menu. The passphrases
// typed and shown live in this dialog only: closing it drops them.
// Loaded after app.js, whose functions these use.

const keyOverlay = document.getElementById("key-overlay");
const keyField = (id) => document.getElementById(id);
const KEY_INPUTS = ["key-current", "key-new", "key-confirm"];
// The agent's answers to a new passphrase it refuses, as codes.
const CHANGE_ERRORS = { same_passphrase: "same_passphrase_error", invalid_passphrase: "invalid_passphrase_error" };
// The open dialog: what it does ("recovery" or "change"), its step ("form", "confirm" or
// "done"), the backup, and on the done step the words to show and the lines under them.
let keyDialog = null;
let keyOpener = null;
let keySuggestionRequest = 0;

// The two entries of a backup's menu, made with the menu's `item`: they need the drive, and
// wait while the backup is busy.
function passphraseMenuItems(d, item) {
  const busy = !!currentStatus && driveBusy(d, currentStatus);
  return [
    item(t("save_recovery_passphrase_dots"), true, () => openKeyDialog(d, "recovery"), busy),
    item(t("change_passphrase_dots"), true, () => openKeyDialog(d, "change"), busy),
  ];
}

function openKeyDialog(d, mode) {
  const remembered = !!d.options?.remember_passphrase && !currentStatus?.config?.paranoid_mode;
  keyDialog = {
    mode,
    step: "form",
    driveId: d.drive_id,
    name: d.label || "",
    hadRecovery: !!d.recovery_passphrase,
    remembered,
    // A remembered passphrase is read by the agent: nothing to type unless it can't.
    needCurrent: !remembered,
    suggestion: null,
    busy: false,
    words: null,
    lead: "",
    lines: [],
  };
  keyOpener = document.activeElement;
  clearKeyFields();
  keyOverlay.querySelectorAll(".password-toggle").forEach((b) => {
    keyField(b.dataset.toggleFor).type = "password";
    b.textContent = t("show");
    b.setAttribute("aria-label", t("show_passphrase"));
  });
  updatePassphraseMeter("key-new", "key-new-meter-bar", "key-new-meter-label");
  if (mode === "change") suggestNewPassphrase();
  renderKeyDialog();
  keyOverlay.classList.remove("hidden");
  setBackgroundInert(true);
  keyField(keyDialog.needCurrent ? "key-current" : mode === "change" ? "key-new" : "key-go").focus();
}

function clearKeyFields() {
  for (const id of KEY_INPUTS) {
    keyField(id).value = "";
    keyField(id).removeAttribute("aria-invalid");
  }
  keyField("key-error").textContent = "";
}

// Closing drops every passphrase the dialog had. Not while a request runs: its answer may be
// the only place the new words are shown.
function closeKeyDialog() {
  if (!keyDialog || keyDialog.busy) return;
  keyDialog = null;
  keySuggestionRequest++;
  clearKeyFields();
  keyField("key-words").textContent = "";
  keyField("key-result-lines").replaceChildren();
  updatePassphraseMeter("key-new", "key-new-meter-bar", "key-new-meter-label");
  keyOverlay.classList.add("hidden");
  setBackgroundInert(false);
  keyOpener?.focus?.();
  keyOpener = null;
}

function renderKeyDialog() {
  const k = keyDialog;
  const change = k.mode === "change";
  const form = k.step === "form";
  const done = k.step === "done";
  keyField("key-title").textContent = `${t(change ? "change_passphrase" : "recovery_passphrase")} — ${k.name || t("this_backup")}`;
  const shown = {
    "key-recovery-lead": !change && form,
    "key-recovery-replaces": !change && form && k.hadRecovery,
    "key-confirm-text": k.step === "confirm",
    "key-result": done,
    "key-current-field": form && k.needCurrent,
    "key-new-fields": change && form,
    // The suggestion needs no second typing; a passphrase of one's own does, as in setup.
    "key-confirm-field": change && form && keyField("key-new").value !== k.suggestion,
    "key-change-warning": change && !done,
    "key-sheet": done,
    "key-go": !done,
  };
  for (const [id, on] of Object.entries(shown)) keyField(id).classList.toggle("hidden", !on);
  keyField("key-result-lead").textContent = k.lead ? t(k.lead) : "";
  keyField("key-words").textContent = k.words || "";
  keyField("key-result-lines").replaceChildren(...k.lines.map((key) => el("li", null, t(key))));
  keyField("key-cancel").textContent = t(done ? "close" : form ? "cancel" : "back");
  keyField("key-go").textContent = t(change ? "change_passphrase" : "make_recovery_passphrase");
  for (const id of ["key-go", "key-cancel", "key-another"]) keyField(id).disabled = k.busy;
}

// Fills the new passphrase with a fresh suggestion; the one shown stays until it arrives.
async function suggestNewPassphrase() {
  const k = keyDialog;
  const request = ++keySuggestionRequest;
  let words = null;
  try {
    const res = await fetch(`${API}/passphrase-suggestion`, { method: "POST" });
    if (res.ok) words = (await res.json()).passphrase || null;
  } catch (_) {
    // Said below; a passphrase of one's own still works.
  }
  if (request !== keySuggestionRequest || keyDialog !== k || k.step !== "form") return;
  if (!words) return showKeyError(t("couldn_t_suggest_a_passphrase"));
  k.suggestion = words;
  keyField("key-new").value = words;
  keyField("key-confirm").value = "";
  updatePassphraseMeter("key-new", "key-new-meter-bar", "key-new-meter-label");
  renderKeyDialog();
}

// Shows `text` under the fields, on the field it is about (`fieldId`) if any.
function showKeyError(text, fieldId = null) {
  for (const id of KEY_INPUTS) keyField(id).removeAttribute("aria-invalid");
  keyField("key-error").textContent = text;
  renderKeyDialog();
  if (!fieldId) return;
  keyField(fieldId).setAttribute("aria-invalid", "true");
  keyField(fieldId).focus();
}

// An answer the agent refused the request with, inline on the field it is about.
function keyFailed(text) {
  const k = keyDialog;
  k.step = "form";
  if (CHANGE_ERRORS[text]) return showKeyError(t(CHANGE_ERRORS[text]), "key-new");
  if (text === t("passphrase_too_short", { n: MIN_PASSPHRASE_LENGTH })) return showKeyError(text, "key-new");
  // Remembered, yet nothing saved here to read: ask for it after all.
  if ([t("enter_your_passphrase"), t("couldn_t_read_the_saved_passph")].includes(text)) {
    k.needCurrent = true;
    return showKeyError(text, "key-current");
  }
  if (text === t("wrong_passphrase")) return showKeyError(text, "key-current");
  showKeyError(text || t("something_went_wrong_please_tr"));
}

async function submitKeyDialog() {
  const k = keyDialog;
  if (!k || k.busy || k.step === "done") return;
  const change = k.mode === "change";
  const current = keyField("key-current").value;
  const next = keyField("key-new").value;
  if (k.needCurrent && !current.trim()) return showKeyError(t("enter_your_passphrase"), "key-current");
  if (change && k.step === "form") {
    const error = checkNewPassphrase(next, next === k.suggestion ? next : keyField("key-confirm").value);
    if (error) return showKeyError(error, error === t("passphrases_do_not_match") ? "key-confirm" : "key-new");
    // Nothing typed proves the user means it: one clear step to confirm.
    if (!k.needCurrent) {
      k.step = "confirm";
      showKeyError("");
      return keyField("key-go").focus();
    }
  }
  const body = { drive_id: k.driveId };
  if (k.needCurrent) body.passphrase = current;
  if (change) body.new_passphrase = next;
  k.busy = true;
  showKeyError("");
  let out = null;
  let text = "";
  try {
    const res = await fetch(`${API}/drives/${change ? "change-passphrase" : "recovery-passphrase"}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (res.ok) out = await res.json();
    // A request the agent couldn't read answers in programmer's words: never show those.
    else text = res.status === 422 ? "" : (await res.text()).trim();
  } catch (_) {
    text = t("agent_offline");
  }
  k.busy = false;
  if (!out) return keyFailed(text);
  if (change) {
    k.words = next;
    k.lead = "passphrase_changed";
    k.lines = [out.recovery_kept && "recovery_still_works", k.remembered && "computer_remembers_new", "other_computers_ask_new"].filter(Boolean);
    // The old passphrase no longer opens this backup.
    sessionPassphrase = null;
  } else {
    k.words = out.passphrase;
    k.lead = "recovery_shown_once";
    k.lines = k.hadRecovery && !out.replaced ? ["earlier_recovery_still_works"] : [];
  }
  k.step = "done";
  clearKeyFields();
  renderKeyDialog();
  keyField("key-sheet").focus();
  fetchStatus();
}

keyField("key-go").addEventListener("click", submitKeyDialog);
keyField("key-another").addEventListener("click", suggestNewPassphrase);
keyField("key-cancel").addEventListener("click", () => {
  if (keyDialog?.step !== "confirm") return closeKeyDialog();
  keyDialog.step = "form";
  renderKeyDialog();
  keyField("key-new").focus();
});
keyField("key-sheet").addEventListener("click", () => {
  const k = keyDialog;
  if (k?.words) openPassphraseSheet(k.driveId, { passphrase: k.words, name: k.name, kind: k.mode === "recovery" ? "recovery" : null });
});
keyField("key-new").addEventListener("input", () => {
  updatePassphraseMeter("key-new", "key-new-meter-bar", "key-new-meter-label");
  renderKeyDialog();
});
// No closing on a click beside the dialog: it may be showing words not yet written down.
keyOverlay.addEventListener("keydown", (e) => {
  if (e.key === "Escape") return closeKeyDialog();
  if (e.key === "Enter" && e.target.tagName === "INPUT") return submitKeyDialog();
  trapModalTab(e, keyOverlay.querySelector(".modal-card"));
});
