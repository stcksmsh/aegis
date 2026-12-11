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
      // A problem Aegis has no fix for: the user can tell us about it (report.js).
      return [again(true), button("link-btn", t("report_this_problem"), openReport)];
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
// Problems that appear together are read together, one line each. The region is emptied first
// and filled a moment later, so screen readers see a change even when a problem that went away
// comes back with the same words.
const announcedProblems = {};
const toAnnounce = new Map(); // drive_id -> "Backup: problem", until the region is filled
let announceTimer = null;
function announceProblem(d, name, sentence) {
  if (announcedProblems[d.drive_id] === sentence) return;
  announcedProblems[d.drive_id] = sentence;
  if (!sentence) {
    toAnnounce.delete(d.drive_id); // gone before it was read: don't read it
    return;
  }
  toAnnounce.set(d.drive_id, `${name}: ${sentence}`);
  if (announceTimer) return;
  const region = document.getElementById("problem-announce");
  region.textContent = "";
  announceTimer = setTimeout(() => {
    announceTimer = null;
    region.replaceChildren(...[...toAnnounce.values()].map((line) => el("p", "", line)));
    toAnnounce.clear();
  }, 100);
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
  let cls = overdue(d) ? "warn" : "muted";
  let text = last ? relativeDays(last) : t("never");
  if (ready && !last) [cls, text] = ["accent", t("connected")];
  else if (ready && age < (reminder || 7) * 86400) [cls, text] = ["ok", t("up_to_date")];
  badge.classList.add(cls);
  badge.textContent = text;
  return cls === "ok";
}

// "9 days ago", "yesterday".
function relativeDays(epoch) {
  return new Intl.RelativeTimeFormat(LANG, { numeric: "auto" }).format(-Math.floor((Date.now() / 1000 - epoch) / 86400), "day");
}

// Past its reminder: the card's age badge turns orange and the tray says so.
function overdue(d) {
  const reminder = d.options?.reminder_days || 0;
  return reminder > 0 && (!d.last_backup_epoch || Date.now() / 1000 - d.last_backup_epoch >= reminder * 86400);
}

// Problems only the user can solve: the window opens for these. Unplugged, stopped or a failed
// check wait on the card instead.
const NEEDS_YOU = ["wrong_passphrase", "drive_read_only", "drive_full", "held_drive_full", "folders_not_found"];

// The tray icon and its line, from /v1/status. The worst state wins: "problem" (a backup's last
// run went wrong, or it keeps old versions until the user checks), then "running", "overdue",
// "idle". `attention`: "<backup>:<problem>" for each problem that opens the window.
function trayStatus(status) {
  const backups = status.trusted_drives || [];
  const attention = [];
  const problems = backups.filter((d) => {
    const state = cardState(d, status);
    const code = state === "problem" && lastRunOf(d, status)?.code;
    if (NEEDS_YOU.includes(code)) attention.push(`${d.drive_id}:${code}`);
    const held = d.options?.cleanup_hold && state !== "running";
    if (held) attention.push(`${d.drive_id}:cleanup_hold`);
    return state === "problem" || held;
  });
  if (problems.length) {
    const text = problems.length === 1
      ? t("tray_needs_you", { name: problems[0].label })
      : t("tray_backups_need_you", { count: problems.length });
    return { state: "problem", text, attention };
  }
  if (status.running) {
    const d = backups.find((b) => (status.running_drive_ids || []).includes(b.drive_id));
    const pct = d && status.backup_progress?.[d.drive_id]?.percent_done;
    const text = !d
      ? t("backing_up_dots")
      : pct != null
        ? t("tray_backing_up_name_pct", { name: d.label, pct: Math.round(pct * 100) })
        : t("tray_backing_up_name", { name: d.label });
    return { state: "running", text, attention };
  }
  const [late] = backups.filter(overdue).sort((a, b) => (a.last_backup_epoch || 0) - (b.last_backup_epoch || 0));
  if (late) {
    const text = late.last_backup_epoch
      ? t("tray_last_backup_ago", { name: late.label, when: relativeDays(late.last_backup_epoch) })
      : t("tray_not_backed_up_yet", { name: late.label });
    return { state: "overdue", text, attention };
  }
  const last = Math.max(0, ...backups.map((d) => d.last_backup_epoch || 0));
  return { state: "idle", text: t("last_backup_when", { when: last ? formatLastBackup(last) : t("never") }), attention };
}
