// Setup step 3: a suggested passphrase (or the user's own), and step 4 for a new backup:
// save the passphrase before Finish while the first backup runs.
// Loaded before app.js, whose functions these use when called.

// The suggestion on step 3: null while none has arrived or the agent couldn't give one.
let suggestedPassphrase = null;
let suggestionFailed = false;
let suggestionRequest = 0;
// "Use my own passphrase instead" is chosen.
let ownPassphrase = false;
// The new backup's passphrase for step 4, in memory only; dropped on Finish or when setup is left.
let savePassphrase = null;
// Step 4 for a new backup: the drive's name, whether it was erased, the backup's name, and why
// the first backup couldn't start ("" if it did).
let saveStep = null;

// A new suggestion from the agent, or null if it couldn't give one (said on screen by the
// caller; a passphrase of one's own still works).
async function fetchSuggestion() {
  try {
    const res = await fetch(`${API}/passphrase-suggestion`, { method: "POST" });
    return res.ok ? (await res.json()).passphrase || null : null;
  } catch (_) {
    return null;
  }
}

// Asks the agent for a new suggestion; the one shown stays until it arrives.
async function suggestPassphrase() {
  const request = ++suggestionRequest;
  const words = await fetchSuggestion();
  if (request !== suggestionRequest) return;
  suggestedPassphrase = words;
  suggestionFailed = !words;
  renderSetup();
}

// Step 3 opens on a fresh suggestion, the remember box from the saved choice.
function resetPassphraseStep(remember) {
  suggestedPassphrase = null;
  suggestionFailed = false;
  ownPassphrase = false;
  savePassphrase = saveStep = null;
  document.getElementById("passphrase-saved").checked = false;
  document.getElementById("remember-passphrase").checked = remember;
  suggestPassphrase();
}

// The picked drive holds another computer's backups and the user didn't choose "Start a new
// backup" or erasing: they are continuing one of them here, so its passphrase is asked for
// (a new one still sets up a separate backup, after asking).
function continuingOnDrive(sel) {
  const d = currentStatus?.drive;
  return !!(
    sel?.mountpoint &&
    d?.connected &&
    d.unknown_backups > 0 &&
    d.mount_path === sel.mountpoint &&
    sel.mountpoint !== newBackupMount &&
    !eraseOption.checked
  );
}

function typingOwnPassphrase(sel) {
  return ownPassphrase || continuingOnDrive(sel);
}

function renderPassphraseStep(sel) {
  const continuing = continuingOnDrive(sel);
  const own = ownPassphrase || continuing;
  for (const [id, key] of [
    ["pass-title", continuing ? "type_this_backup_s_passphrase" : "lock_it_with_a_passphrase"],
    ["pass-lead", continuing ? "continuing_passphrase_lead" : "passphrase_step_lead"],
  ]) {
    const node = document.getElementById(id);
    node.dataset.i18n = key;
    node.textContent = t(key);
  }
  // An existing passphrase is typed once: no confirm field, meter or hint for making one up.
  for (const node of document.querySelectorAll("#pass-own .new-only")) node.classList.toggle("hidden", continuing);
  document.getElementById("passphrase").autocomplete = continuing ? "current-password" : "new-password";
  document.getElementById("pass-use-suggested").classList.toggle("hidden", continuing);
  document.getElementById("pass-suggested").classList.toggle("hidden", own);
  document.getElementById("pass-own").classList.toggle("hidden", !own);
  document.getElementById("pass-words").textContent = suggestedPassphrase || "";
  document.getElementById("pass-strength").classList.toggle("hidden", !suggestedPassphrase);
  document.getElementById("pass-unavailable").classList.toggle("hidden", !suggestionFailed);
}

// The passphrase typed to continue a backup opened none and the user wants a separate one: it
// needs a passphrase by the new-backup rules, so step 3 starts over as for "Start a new backup".
function askNewPassphrase(mountPath) {
  newBackupMount = mountPath;
  clearPassphraseFields("passphrase", "passphrase-confirm");
  if (!suggestedPassphrase) suggestPassphrase();
}

// The passphrase Continue sets the drive up with, or an error message.
function chosenPassphrase(sel) {
  if (!typingOwnPassphrase(sel)) return suggestedPassphrase ? { passphrase: suggestedPassphrase } : { error: t("couldn_t_suggest_a_passphrase") };
  const passphrase = document.getElementById("passphrase").value;
  if (continuingOnDrive(sel)) return passphrase ? { passphrase } : { error: t("enter_your_passphrase") };
  const error = checkNewPassphrase(passphrase, document.getElementById("passphrase-confirm").value);
  return error ? { error } : { passphrase };
}

// A new backup is set up: show its sheet preview and start its first backup.
async function openSaveStep(passphrase, info) {
  savePassphrase = passphrase;
  saveStep = { ...info, startError: "" };
  document.getElementById("passphrase-saved").checked = false;
  try {
    const res = await fetch(`${API}/backup/run`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ drive_id: pickedInstanceId, passphrase }),
    });
    // 409: it is already running, which is what was wanted.
    if (!res.ok && res.status !== 409) saveStep.startError = (await res.text()).trim() || t("couldn_t_start_the_backup_plea");
  } catch (_) {
    saveStep.startError = t("couldn_t_start_the_backup_plea");
  }
  renderSetup();
}

// Setup is left or finished: nothing keeps a passphrase, in memory or on screen.
function leavePassphraseSteps() {
  suggestionRequest++; // a suggestion still on its way is dropped
  suggestedPassphrase = savePassphrase = saveStep = null;
  for (const id of ["pass-words", "sheet-preview-pass"]) document.getElementById(id).textContent = "";
  document.getElementById("sheet-preview-pdf-status").classList.add("hidden");
  document.getElementById("sheet-frame").srcdoc = "";
  clearPassphraseFields("passphrase", "passphrase-confirm");
}

// The new backup's name ("" before it has one), as the sheet shows it.
function saveStepName(status) {
  return (status?.trusted_drives || []).find((d) => d.drive_id === pickedInstanceId)?.label || saveStep?.label || "";
}

function renderSaveStep(status) {
  const saving = !!saveStep;
  document.getElementById("setup-save").classList.toggle("hidden", !saving);
  document.getElementById("setup-next-steps").classList.toggle("hidden", saving);
  if (!saving) return;
  const name = saveStepName(status) || t("your_backup");
  document.getElementById("sheet-preview-title").textContent = `${t("sheet_title")} · ${name}`;
  document.getElementById("sheet-preview-pass").textContent = savePassphrase;
  document.getElementById("sheet-preview-meta").textContent = t("sheet_preview_meta", {
    drive: saveStep.drive,
    date: new Date().toLocaleDateString(LANG, { day: "numeric", month: "short", year: "numeric" }),
  });
  renderFirstBackup(status);
}

// ✓ Drive prepared, then the first backup: starting, its progress, finished or failed. Then the
// check that its files come back: waiting, running, ✓ Your backup works, or a problem.
function renderFirstBackup(status) {
  const row = (icon, title, ...body) => {
    const li = el("li", `done-row ${icon}`);
    const text = el("div", "done-row-text");
    text.append(el("span", "done-row-title", title), ...body);
    li.append(el("span", "done-icon"), text);
    return li;
  };
  const prepared = row(
    "ok",
    t("drive_prepared"),
    el("span", "muted", t(saveStep.erased ? "drive_erased_and_ready" : "drive_ready_files_kept", { drive: saveStep.drive }))
  );
  const close = t("you_can_close_this_window");
  const id = pickedInstanceId;
  const run = lastRunOf({ drive_id: id }, status || {});
  const checking = checkingRestore(id, status);
  let backup;
  if ((status?.running_drive_ids || []).includes(id) && !checking) {
    const prog = status.backup_progress?.[id];
    if (prog?.total_files) {
      const pct = Math.round((prog.percent_done || 0) * 100);
      const meter = el("div", "meter");
      const bar = el("div", "meter-bar");
      bar.style.width = `${pct}%`;
      meter.append(bar);
      const live = status.last_run?.drive_id === id ? status.last_run : null;
      backup = row("busy", t("first_backup_percent", { pct }), meter, el("span", "muted", `${progressSentence(prog, live)} ${close}`));
    } else {
      backup = row("busy", t("first_backup"), el("span", "muted", `${prog?.message || t("backing_up_dots")} ${close}`));
    }
  } else if (run) {
    backup = row(run.status === "Failed" ? "failed" : "ok", t("first_backup"), el("span", "muted", run.message));
  } else if (saveStep.startError) {
    backup = row("failed", t("first_backup"), el("span", "muted", saveStep.startError));
  } else {
    backup = row("busy", t("first_backup"), el("span", "muted", `${t("backing_up_dots")} ${close}`));
  }
  const rows = [prepared, backup];
  const result = (status?.trusted_drives || []).find((d) => d.drive_id === id)?.restore_test;
  if (checking) {
    rows.push(row("busy", t("test_restore"), el("span", "muted", t("testing_restore_body"))));
  } else if (result?.ok) {
    rows.push(row("ok", t("test_restore"), el("span", "muted", t("your_backup_works_body"))), row("ok", t("your_backup_works")));
  } else if (result) {
    // Off while its request runs; on again once it settles, even if the row isn't rebuilt.
    const again = button("btn secondary", t("try_again"), async () => {
      again.disabled = true;
      try {
        await checkRestore(id, { passphrase: savePassphrase, say: false });
      } finally {
        again.disabled = false;
      }
    });
    rows.push(row("failed", t("restore_test_failed"), el("span", "muted", t("restore_test_failed_body")), again));
  } else if (!run && !saveStep.startError) {
    rows.push(row("pending", t("test_restore")));
  }
  const list = document.getElementById("done-progress");
  // Rebuilt only when something shown changed, so the refresh every 1.5 s doesn't flicker.
  const shown = rows.map((r) => r.outerHTML).join("");
  if (list.dataset.shown !== shown) {
    list.dataset.shown = shown;
    list.replaceChildren(...rows);
  }
}

document.getElementById("pass-another").addEventListener("click", suggestPassphrase);
document.getElementById("pass-use-own").addEventListener("click", () => {
  ownPassphrase = true;
  renderSetup();
  document.getElementById("passphrase").focus();
});
document.getElementById("pass-use-suggested").addEventListener("click", () => {
  ownPassphrase = false;
  if (!suggestedPassphrase) suggestPassphrase();
  renderSetup();
});
document.getElementById("passphrase-saved").addEventListener("change", () => renderSetup());
document.getElementById("sheet-preview-print").addEventListener("click", () =>
  openPassphraseSheet(pickedInstanceId, { passphrase: savePassphrase, print: true, name: saveStepName(currentStatus) })
);
document.getElementById("sheet-preview-pdf").addEventListener("click", () =>
  saveSheetPdf(() => fetchPassphraseSheet(pickedInstanceId, savePassphrase), saveStepName(currentStatus), "sheet-preview-pdf-status")
);
