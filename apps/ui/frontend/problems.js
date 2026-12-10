// What went wrong with a backup, and the button that fixes it. The agent names the problem
// (run.code) and already says it in plain words (run.message); the card picks the fix here.
// A code this version doesn't know gets Try again.

const BACKUP_STUCK_THRESHOLD_SEC = 30 * 60; // 30 minutes

// How to make a drive writable again, for this computer's system.
const READ_ONLY_HELP = /Windows/.test(navigator.userAgent)
  ? "drive_read_only_help_windows"
  : /Mac/.test(navigator.userAgent)
    ? "drive_read_only_help_mac"
    : "drive_read_only_help_linux";

function problemButtons(d, code, canRun, busy) {
  const off = !d.is_connected || !canRun || busy;
  const btn = (primary, key, onClick, disabled = false) =>
    button(primary ? "btn primary" : "btn secondary", t(key), onClick, disabled);
  const again = (primary) => btn(primary, "try_again", () => startBackup(d.drive_id), off);
  const freeUp = (primary) => btn(primary, "free_up_space", freeUpSpace, !d.is_connected);
  switch (code) {
    case "drive_read_only":
      return [btn(true, "how_to_fix", () => uiAlert(t(READ_ONLY_HELP), t("how_to_fix"))), again(false)];
    case "wrong_passphrase":
      return [
        btn(true, "try_again", () => askAndBackUp(d, "enter_passphrase_for"), off),
        btn(false, "use_recovery_passphrase", () => askAndBackUp(d, "enter_recovery_passphrase_for"), off),
      ];
    case "drive_full":
      return [btn(true, "choose_what_to_keep", () => openBackupOptions(d, "cleanup", t("cleanup_of_old_versions"))), freeUp(false)];
    case "held_drive_full":
      return [freeUp(true)];
    case "unplugged":
      return [btn(true, "back_up_now", () => startBackup(d.drive_id), off)];
    case "folders_not_found":
      return [btn(true, "choose_folders", () => openEditFoldersModal(d))];
    case "engine_missing":
      return [btn(true, "reinstall_aegis", () => postPlain("/download-page", {}, t("couldn_t_open_the_web_page")))];
    case "check_failed":
      return [btn(true, "check_again", () => checkRestore(d.drive_id), off)];
    default:
      return [again(true)];
  }
}

// The passphrase was wrong: ask for it again (or for the recovery one) and start the backup.
async function askAndBackUp(d, promptKey) {
  const passphrase = await requestPassphrase(t(promptKey, { name: d.label || t("this_backup") }));
  if (!passphrase) return;
  const res = await fetch(`${API}/backup/run`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ drive_id: d.drive_id, passphrase }),
  });
  if (!res.ok) uiAlert((await res.text()).trim() || t("couldn_t_start_the_backup_plea"), t("backup_not_started"));
  fetchStatus();
}

// The drive's files, to delete some by hand. Outside the app (a browser) only the hint.
function freeUpSpace() {
  const path = currentStatus?.drive?.mount_path;
  if (path && (window.__TAURI__?.core?.invoke || window.__TAURI__?.invoke)) openFolderPath(path);
  else uiAlert(t("free_up_space_hint"), t("free_up_space"));
}

// A POST whose answer is only OK or a plain sentence to show.
async function postPlain(path, payload, fallback) {
  try {
    const res = await fetch(`${API}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!res.ok) uiAlert((await res.text()).trim() || fallback);
    return res.ok;
  } catch {
    uiAlert(t("agent_offline"));
    return false;
  }
}

// Stop on a backing-up card. Not while old versions are cleaned up or the backup is checked:
// those end soon and cleanup can't stop halfway.
function stopButton(d, status) {
  const run = status.last_runs?.[d.drive_id];
  const finishing = run && !run.finished_epoch && run.phase !== "BackingUp";
  return button("btn ghost", t("stop"), async () => {
    if (await postPlain("/backup/cancel", { drive_id: d.drive_id }, t("something_went_wrong_please_tr"))) fetchStatus();
  }, !agentOnline || finishing);
}

// Cards are rebuilt on every change, so their own text isn't reliably read out: a problem goes
// to one alert region that stays on the page, once per problem ("" = this backup has none).
const announcedProblems = {};
function announceProblem(d, name, sentence) {
  if (announcedProblems[d.drive_id] === sentence) return;
  announcedProblems[d.drive_id] = sentence;
  if (sentence) document.getElementById("problem-announce").textContent = `${name}: ${sentence}`;
}

// A stopped backup isn't a problem: the card is as before, with a short note.
function stoppedNote(d, status, state) {
  const stopped = state !== "running" && (status.stopped_drive_ids || []).includes(d.drive_id);
  return stopped ? [el("p", "card-sentence", t("backup_stopped"))] : [];
}

// Some backup has run for half an hour or more.
function backupRunningLong(status) {
  const now = Date.now() / 1000;
  return (status?.running_drive_ids || []).some((id) => {
    const run = status.last_runs?.[id];
    return run && !run.finished_epoch && now - run.started_epoch >= BACKUP_STUCK_THRESHOLD_SEC;
  });
}

// "Up to date" (only on a plugged-in card) while the last backup is recent: younger than the
// reminder, or a week with reminders off. Older: how long ago, in warning colour once a
// reminder is due. Returns whether it is up to date.
function setAgeBadge(badge, d, ready) {
  const last = d.last_backup_epoch;
  const reminder = d.options?.reminder_days || 0;
  const age = Date.now() / 1000 - (last || 0);
  let cls = reminder > 0 && (!last || age >= reminder * 86400) ? "warn" : "muted";
  let text = last ? new Intl.RelativeTimeFormat(LANG, { numeric: "auto" }).format(-Math.floor(age / 86400), "day") : t("never");
  if (ready && !last) [cls, text] = ["accent", t("connected")];
  else if (ready && age < (reminder || 7) * 86400) [cls, text] = ["ok", t("up_to_date")];
  badge.classList.add(cls);
  badge.textContent = text;
  return cls === "ok";
}
