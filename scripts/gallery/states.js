// Every screen the gallery captures. A state is: a file name, the agent's answers (fixture
// data in the shapes apps/agent/src/ipc.rs returns), and the clicks that reach the screen.
// See README.md for how to add one.
const fs = require("fs");
const path = require("path");

const LOCALES = path.join(__dirname, "../../locales");
// The page's clock is frozen here, so "2 days ago" and "today at 14:00" never change.
const NOW = Date.UTC(2026, 2, 12, 15, 0) / 1000;
const DAY = 86400;
const MOUNT = "/media/ana/SANDISK";
const PASS = "maple-orbit-candle-river";
// What POST /passphrase-suggestion answers, in turn: the first on step 3, the next on "Suggest another".
const SUGGESTED = ["maple orbit tundra violin", "candle river atlas pepper"];
// POST /folders/size answers: the three usual folders and the folder the picker adds.
const FOLDER_SIZES = {
  "~/Documents": { bytes: 2.3e9, files: 1830, complete: true },
  "~/Pictures": { bytes: 10.1e9, files: 12400, complete: true },
  "~/Desktop": { bytes: 1.2e9, files: 96, complete: true },
  "/home/ana/Recipes": { bytes: 0.31e9, files: 1, complete: true },
};

function readLocale(code) {
  const all = JSON.parse(fs.readFileSync(path.join(LOCALES, `${code}.json`), "utf8"));
  // Empty = not translated yet: the agent falls back to English for those.
  return Object.fromEntries(Object.entries(all).filter(([, v]) => typeof v === "string" && v));
}

// Same result as GET /v1/i18n (apps/agent/src/i18n.rs): the language on top of English, where
// a plural family the language translated drops English's forms.
function i18n(lang) {
  const en = readLocale("en");
  const own = lang === "en" ? {} : readLocale(lang);
  const pluralBase = (k) => k.match(/^(.*)_(zero|one|two|few|many)$/)?.[1];
  const strings = Object.fromEntries(
    Object.entries(en).filter(([k]) => !(pluralBase(k) && `${pluralBase(k)}_other` in own))
  );
  Object.assign(strings, own);
  const codes = fs.readdirSync(LOCALES).map((f) => f.replace(/\.json$/, "")).filter((c) => c !== "en").sort();
  const languages = [{ code: "en", name: en.language_name }];
  for (const code of codes) {
    languages.push({ code, name: readLocale(code).language_name || code });
    if (code === "sr") languages.push({ code: "sr-Latn", name: "Srpski (latinica)" });
  }
  return { lang, strings, languages };
}

// Fixture builders in one language: texts the agent sends (folder names, run messages) come
// in the language the app shows.
function fixtures(lang) {
  const catalog = i18n(lang);
  const t = (key, args = {}) =>
    catalog.strings[key].replace(/\{\{\s*(\w+)\s*\}\}/g, (m, name) => (name in args ? String(args[name]) : m));
  const DEFAULT_FOLDERS = ["Documents", "Pictures", "Desktop"];

  // One backup as GET /status lists it (TrustedDriveSummary).
  // `test`: the result of its last restore check ({ epoch, ok }), if any.
  const backup = (id, label, { connected = false, last = NOW - 2 * DAY, folders = DEFAULT_FOLDERS, test = null } = {}) => {
    const sources = folders.map((f) =>
      DEFAULT_FOLDERS.includes(f)
        ? { label: t(f.toLowerCase()), path: `~/${f}` }
        : { label: f, path: `/home/ana/${f}` }
    );
    return {
      drive_id: id,
      label,
      is_connected: connected,
      last_backup_epoch: last,
      backup_source_labels: sources.map((s) => s.label),
      backup_sources: sources,
      ...(test ? { restore_test: test } : {}),
      options: {
        include_patterns: [],
        exclude_patterns: ["node_modules", "*.tmp"],
        retention: { enabled: true, keep_last: 0, keep_daily: 7, keep_weekly: 4, keep_monthly: 12, keep_yearly: 0, min_snapshots: 3 },
        quick_verify: true,
        deep_verify: false,
        delete_oldest_when_full: true,
        auto_backup_on_insert: true,
        remember_passphrase: true,
        reminder_days: 7,
        backup_interval_hours: 0,
      },
    };
  };

  // RunResult. `ago`: seconds before NOW it finished; null = still running. `drive`: the backup it ran.
  // `code`: what went wrong (state.rs codes), if anything.
  const run = (status, message, ago = 3600, phase = "Completed", drive = "b1", code = null) => ({
    ...(code ? { code } : {}),
    drive_id: drive,
    status,
    phase,
    started_epoch: NOW - (ago ?? 0) - 300,
    finished_epoch: ago == null ? null : NOW - ago,
    message,
    interrupted: false,
    snapshot_id: null,
    repository_id: null,
    data_added: null,
    files_processed: null,
    drive_almost_full: false,
  });

  // Live progress of a running backup (BackupProgress).
  const progress = (pct, files, total) => ({
    percent_done: pct / 100,
    message: t("backing_up_files", { pct, done: files, total }),
    files_done: files,
    total_files: total,
    bytes_done: Math.round(2.9e9 * (pct / 100)),
    total_bytes: 2.9e9,
  });

  // GET /status. `newDrive`: a USB drive is plugged in that Aegis hasn't set up. `free`: free
  // bytes on the plugged-in drive (of 30.8 GB). `unknown`: backups on the plugged-in drive made
  // on another computer. `checking`: backups whose restore check is running. `thorough`: backups
  // the agent is checking thoroughly. `lastRuns`: each backup's last run (default: `lastRun`'s
  // backup's). `stopped`: backups the user stopped.
  const status = ({ backups = [], firstRun = false, newDrive = false, running = {}, lastRun = null, lastRuns = null, stopped = [], language = null, free = 18.2e9, unknown = 0, checking = [], thorough = [] } = {}) => {
    const here = backups.filter((b) => b.is_connected);
    const drive = here.length
      ? {
          connected: true,
          trusted: true,
          drive_id: here[0].drive_id,
          instance_ids: here.map((b) => b.drive_id),
          label: here[0].label,
          mount_path: MOUNT,
          devnode: "/dev/sdb1",
          free_bytes: free,
          total_bytes: 30.8e9,
          unknown_backups: unknown,
        }
      : {
          connected: newDrive,
          trusted: false,
          drive_id: null,
          instance_ids: [],
          label: null,
          mount_path: newDrive ? MOUNT : null,
          devnode: newDrive ? "/dev/sdb1" : null,
          free_bytes: null,
          total_bytes: null,
          unknown_backups: newDrive ? unknown : 0,
        };
    return {
      first_run: firstRun,
      drive,
      last_run: lastRun,
      last_runs: lastRuns ?? (lastRun?.drive_id ? { [lastRun.drive_id]: lastRun } : {}),
      stopped_drive_ids: stopped,
      running: Object.keys(running).length > 0,
      running_drive_ids: Object.keys(running),
      restore_test_drive_ids: checking,
      thorough_check_drive_ids: thorough,
      restic_available: true,
      config: {
        backup_sources: DEFAULT_FOLDERS.map((f) => t(f.toLowerCase())),
        paranoid_mode: false,
        update_policy: "security",
        beta_updates: false,
        language,
      },
      trusted_drives: backups,
      backup_progress: running,
    };
  };

  // GET /devices: one USB stick, opened at MOUNT.
  const usb = (model = "SanDisk Ultra") => ({
    devices: [
      {
        path: "/dev/sdb",
        name: "sdb",
        size: "28.7G",
        model,
        removable: true,
        partitions: [
          { path: "/dev/sdb1", name: "sdb1", size: "28.7G", fstype: "exfat", mountpoints: [MOUNT], free_bytes: 18.2e9, total_bytes: 30.8e9 },
        ],
      },
    ],
  });

  // GET /devices: the stick, a Windows-formatted disk not opened yet, and a second disk inside
  // this computer, shaped the way the agent lists drives on Windows.
  const drives = () => ({
    devices: [
      ...usb().devices,
      {
        path: "/dev/sdc",
        name: "sdc",
        size: "931.5G",
        model: "WD Elements",
        removable: true,
        partitions: [{ path: "/dev/sdc1", name: "sdc1", size: "931.5G", fstype: "ntfs", mountpoints: [], free_bytes: null, total_bytes: null }],
      },
      {
        path: "D:\\",
        name: "Data",
        size: "476.9G",
        model: null,
        removable: true,
        internal: true,
        partitions: [{ path: "D:\\", name: "Data", size: "476.9G", fstype: "NTFS", mountpoints: ["D:\\"], free_bytes: 210.4e9, total_bytes: 512.1e9 }],
      },
    ],
  });

  return { t, i18n: catalog, backup, run, progress, status, usb, drives };
}

// Answers every state starts from; a state's `api` replaces single entries.
function baseApi(f) {
  let suggestions = 0;
  return {
    "POST /passphrase-suggestion": () => ({ passphrase: SUGGESTED[suggestions++ % SUGGESTED.length] }),
    "GET /i18n": f.i18n,
    "GET /status": f.status(),
    "GET /devices": { devices: [] },
    "GET /preflight": { restic: true, can_list: true, can_mount: true, can_format: true, can_wipe: false, platform: "linux" },
    "POST /folders/size": (body) => FOLDER_SIZES[body.path],
  };
}

// --- Shared fixtures and clicks ---------------------------------------------------------

const upToDate = (f, extra = {}) =>
  f.status({
    backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600 })],
    lastRun: f.run("Success", f.t("everything_saved"), 3600),
    ...extra,
  });
const homeUpToDate = (f) => ({ "GET /status": upToDate(f), "GET /devices": f.usb() });
const seeBackups = (ui) => ui.see(".backup-card");
// Two backups on the plugged-in drive and one whose drive is elsewhere.
const threeBackups = (f) => [
  f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600 }),
  f.backup("b2", "Work documents", { connected: true, last: NOW - 5 * DAY, folders: ["Documents", "Invoices"] }),
  f.backup("b3", "Old desktop computer", { last: NOW - 40 * DAY, folders: ["Pictures"] }),
];
// Restore for Family laptop: eight versions (today, yesterday, this week, older) and a small tree.
const restoreApi = (f, extra = {}) => ({
  "GET /status": upToDate(f),
  "GET /devices": f.usb(),
  "POST /snapshots": {
    snapshots: [3600, DAY + 3600, 3 * DAY, 5 * DAY, 9 * DAY, 20 * DAY, 40 * DAY, 90 * DAY].map((ago, i) => ({
      id: `snap${i}`,
      time: new Date((NOW - ago) * 1000).toISOString(),
      hostname: "ana-laptop",
      tags: null,
      paths: ["/home/ana/Documents", "/home/ana/Pictures", "/home/ana/Desktop"],
    })),
  },
  "POST /snapshots/stats": { total_size: 2.9e9, total_file_count: 3120 },
  "POST /snapshots/browse": (body) => {
    const at = body.path || "/home/ana";
    const dir = (name) => ({ name, path: `${at}/${name}`, type: "dir", size: null, mtime: null });
    const file = (name, size) => ({ name, path: `${at}/${name}`, type: "file", size, mtime: null });
    return {
      entries: body.path
        ? [dir("Taxes"), file("Budget 2026.ods", 48200), file("Letter to Ana.txt", 1200), file("Passport scan.pdf", 2.4e6)]
        : [dir("Documents"), dir("Pictures"), dir("Desktop")],
    };
  },
  ...extra,
});
// Restore from Family laptop's card, in the app (Choose another folder shows): the latest
// version picked by itself.
async function openRestoreScreen(ui) {
  await picker(ui, null);
  await ui.click('.backup-card[data-drive-id="b1"] .card-actions .btn.secondary');
  await textIs(ui, "#restore-title", "Restore from Family laptop");
  await ui.see('.restore-version[aria-pressed="true"]');
}
// Opens the second card's ⋯ menu from the keyboard.
async function openMenu(ui) {
  await ui.see('.backup-card[data-drive-id="b2"] .card-more-wrap button');
  await ui.page.focus('.backup-card[data-drive-id="b2"] .card-more-wrap button');
  await ui.page.keyboard.press("Enter");
  await ui.see('.backup-card[data-drive-id="b2"] .card-menu:not(.hidden)');
}
// Throws unless keyboard focus is on `sel`.
async function focusIs(ui, sel) {
  if (!(await ui.page.$eval(sel, (el) => el === document.activeElement))) throw new Error(`focus is not on ${sel}`);
}
// Chooses item `n` of the second card's ⋯ menu with the mouse, the way Safari on macOS does it:
// a mouse press on a button doesn't focus it and drops the focus, unless the page prevents it.
async function mouseMenuItem(ui, n) {
  await ui.page.evaluate(() =>
    document.addEventListener("mousedown", (e) => {
      if (!e.defaultPrevented) document.activeElement?.blur();
    })
  );
  await ui.click('.backup-card[data-drive-id="b2"] .card-more-wrap > button');
  await ui.click(`.backup-card[data-drive-id="b2"] .card-menu:not(.hidden) .card-menu-item:nth-child(${n})`);
}
// Throws unless the open menu in `sel` lists the texts of `keys`, in order ("-" is the line
// before the destructive entries).
async function menuIs(ui, sel, keys) {
  const strings = i18n("en").strings;
  const want = keys.map((k) => (k === "-" ? "-" : strings[k]));
  const got = await ui.page.$$eval(`${sel} .card-menu:not(.hidden) > *`, (els) =>
    els.map((e) => (e.classList.contains("card-menu-sep") ? "-" : e.textContent))
  );
  if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`menu shows ${JSON.stringify(got)}, not ${JSON.stringify(want)}`);
}
const MENU = [
  "folders_dots",
  "cleanup_of_old_versions_dots",
  "reminders_and_automatic_backups_dots",
  "checks_dots",
  "check_restore_works",
  "print_passphrase_sheet_dots",
  "save_recovery_passphrase_dots",
  "change_passphrase_dots",
  "save_drive_details_dots",
  "rename",
  "-",
  "forget_on_this_computer",
  "delete_from_drive",
];
// The second card's options as POST /drives/update must send them: only for b2, only `options`.
const b2Options = (want) => (body) =>
  JSON.stringify(body) === JSON.stringify({ drive_id: "b2", options: want }) ? {} : undefined;
// Get files back on a drive with three backups from elsewhere: the passphrase opens one (c7)
// for restoring only, straight into Restore, where its versions list with the passphrase just typed.
const getFilesBackApi = (f) => ({
  ...foundDrive(f, 3),
  "POST /drives/setup": (body) => {
    const want = {
      mount_path: MOUNT,
      label: null,
      backup_sources: null,
      passphrase: PASS,
      remember_passphrase: true,
      paranoid_mode: false,
      restore_only: true,
    };
    if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
    return { drive_id: "c7", repository_id: "r7", existing: true, previous_computers: [], joined: false, added_folders: [] };
  },
  "POST /snapshots": (body) =>
    JSON.stringify(body) === JSON.stringify({ drive_id: "c7", passphrase: PASS })
      ? { snapshots: [{ id: "snapc", time: new Date((NOW - 30 * DAY) * 1000).toISOString(), hostname: "old-laptop", tags: null, paths: ["/home/ana/Documents"] }] }
      : undefined,
  "POST /snapshots/stats": { total_size: 4.1e8, total_file_count: 512 },
});
async function getFilesBack(ui) {
  await driveFound(ui, 3);
  await ui.click("#found-restore");
  await ui.type("#modal-passphrase", PASS);
  await ui.click("#modal-confirm");
  await ui.see("#restore:not(.hidden)");
  await ui.see('.restore-version[aria-pressed="true"]');
}
// Status after b2 is gone from this computer.
const withoutB2 = (f, api) => {
  api["GET /status"] = f.status({ backups: threeBackups(f).filter((b) => b.drive_id !== "b2") });
  return {};
};
const b2Gone = (ui) => ui.page.waitForFunction(() => !document.querySelector('.backup-card[data-drive-id="b2"]'), { timeout: 5000 });

// First run: setup opens by itself, with a USB stick plugged in. Setting it up turns the
// agent's status into "one backup, on this drive"; its first backup then runs at 78%.
// `extra`: more for every status (e.g. the language).
const firstRun = (f, extra = {}) => ({
  "GET /status": f.status({ firstRun: true, newDrive: true, ...extra }),
  "GET /devices": f.usb(),
  "POST /drives/setup": (body, api) => {
    api["GET /status"] = f.status({ backups: [f.backup("b1", body.label || "Family laptop", { connected: true, last: null })], ...extra });
    return { drive_id: "b1", repository_id: "r1", existing: false, previous_computers: [], joined: false, added_folders: [] };
  },
  "POST /backup/run": firstBackup(f, SUGGESTED[0], extra),
});
// Step 4 starts the first backup with the passphrase just chosen; any other body fails the state.
const firstBackup = (f, passphrase, extra = {}) => (body, api) => {
  if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1", passphrase })) return undefined;
  const prog = f.progress(78, 2433, 3120);
  api["GET /status"] = f.status({
    backups: [f.backup("b1", "Family laptop", { connected: true, last: null })],
    running: { b1: prog },
    lastRun: f.run("Success", prog.message, null, "BackingUp"),
    ...extra,
  });
  return {};
};
// First run whose first backup has just finished: its restore check is running (`test` null) or
// done with `test`. The backup request must carry the suggested passphrase, as in firstBackup.
const firstRunChecked = (f, test) => ({
  ...firstRun(f),
  "POST /backup/run": (body, api) => {
    if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1", passphrase: SUGGESTED[0] })) return undefined;
    api["GET /status"] = f.status({
      backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 60, test })],
      lastRun: f.run("Success", f.t("everything_saved"), 60),
      checking: test ? [] : ["b1"],
    });
    return {};
  },
});
// Step 4 with the first backup done: Drive prepared, First backup, then the restore check rows.
async function reachCheckRows(ui) {
  await setupPassphrase(ui);
  await ui.click("#setup-next");
  await textIs(ui, "#setup-save:not(.hidden) #sheet-preview-pass", SUGGESTED[0]);
  await ui.see("#done-progress .done-row.ok:nth-child(2)");
}

// One backup already, a new stick plugged in: what Add backup opens on.
const oneBackup = (f) => ({
  "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY })], newDrive: true }),
  "GET /devices": f.usb(),
});
const setupDrives = (ui) => ui.see('.setup-step[data-step="0"]:not(.hidden) input[name="setup-drive"]:checked');
// The desktop app's folder picker, answering `path`; other commands as before (inApp states).
const picker = (ui, path) =>
  ui.page.evaluate((p) => {
    const before = window.__TAURI__?.core?.invoke;
    window.__TAURI__ = { core: { invoke: async (cmd, args) => (cmd === "select_folder" ? p : before ? before(cmd, args) : null) } };
  }, path);
async function setupFolders(ui) {
  await setupDrives(ui);
  await picker(ui, "/home/ana/Recipes");
  await ui.click("#setup-next");
  await ui.see('.setup-step[data-step="1"]:not(.hidden) #src-docs:checked');
}
async function setupAddedFolder(ui) {
  await setupFolders(ui);
  await ui.click("#add-folder");
  await ui.see(".folder-card.custom input:checked");
}
async function setupPassphrase(ui) {
  await setupAddedFolder(ui);
  await ui.click("#src-desktop");
  await ui.type("#setup-name", "Family laptop");
  await ui.click("#setup-next");
  await textIs(ui, "#pass-words", SUGGESTED[0]);
}
// Continue on the suggestion: step 4, Finish locked until the passphrase is saved.
async function reachSaveStep(ui) {
  await setupPassphrase(ui);
  await ui.click("#setup-next");
  await textIs(ui, "#setup-save:not(.hidden) #sheet-preview-pass", SUGGESTED[0]);
  await ui.see(".done-row.busy .meter-bar");
  await disabled(ui, "#setup-next");
  await ui.see("#sheet-preview-print");
}
// Outside the desktop app there is no save dialog: Print only.
async function setupSaveStep(ui) {
  await reachSaveStep(ui);
  await notShown(ui, "#sheet-preview-pdf");
}
// Fails unless the saved box and the rest of its card show whole above the footer, unscrolled.
async function savedBoxFits(ui) {
  const { box, footer, scrolled } = await ui.page.evaluate(() => {
    const label = document.querySelector("#passphrase-saved").closest("label").getBoundingClientRect();
    const card = document.querySelector("#passphrase-saved").closest(".setup-card").getBoundingClientRect();
    const scroller = [...document.querySelectorAll("*")].find((n) => n.scrollTop > 0);
    return {
      box: { top: label.top, bottom: Math.max(label.bottom, card.bottom) },
      footer: document.querySelector(".setup-footer").getBoundingClientRect().top,
      scrolled: !!scroller || window.scrollY > 0,
    };
  });
  if (scrolled) throw new Error("the page scrolled");
  if (box.top < 0 || box.bottom > footer) throw new Error(`the saved box spans ${box.top}-${box.bottom}, the footer starts at ${footer}`);
}
// The agent's sheet for the new backup, only when asked with its passphrase.
const sheetApi = (f, lang) => ({
  ...firstRun(f, lang && { language: lang }),
  "POST /drives/passphrase-sheet": (body) =>
    JSON.stringify(body) === JSON.stringify({ drive_id: "b1", passphrase: SUGGESTED[0] })
      ? { html: `<!doctype html><html><body><h1>Aegis</h1><b>Passphrase</b><div class="pass">${SUGGESTED[0]}</div></body></html>` }
      : undefined,
});
// Not now on the drive-found screen, then Add backup on that drive, to step 3; fails unless it
// asks for the backup's passphrase in one field, with no suggestion and none of the aids for
// making up a new one (confirm field, meter, hint).
async function continuingStep3(ui) {
  await driveFound(ui, 3);
  await ui.click("#found-not-now");
  await ui.click("#add-backup-btn");
  await setupDrives(ui);
  await ui.click("#setup-next");
  await ui.click("#setup-next");
  await continuingStep3Shown(ui);
}
async function continuingStep3Shown(ui) {
  await textIs(ui, "#pass-title", i18n("en").strings.type_this_backup_s_passphrase);
  await ui.see("#passphrase");
  const aids = ["#passphrase-confirm", "#pass-own .passphrase-meter", "#pass-own .passphrase-hint"];
  for (const sel of ["#pass-suggested", "#pass-another", "#pass-use-suggested", ...aids]) {
    const node = await ui.page.$(sel);
    if (node && (await node.isVisible())) throw new Error(`${sel} is showing`);
  }
}
// Runs in the page: the agent's answer (409) when a passphrase opens none of the drive's
// backups, for any drive setup that doesn't ask for a separate backup.
function opensNoBackup() {
  const real = window.fetch;
  window.fetch = (url, opts) =>
    String(url).endsWith("/drives/setup") && !JSON.parse(opts.body).new_instance
      ? Promise.resolve(new Response("opens none", { status: 409 }))
      : real(url, opts);
}
async function disabled(ui, sel) {
  if (!(await ui.page.$eval(sel, (el) => el.disabled))) throw new Error(`${sel} is not disabled`);
}
// Fails if `sel` is on screen.
async function notShown(ui, sel) {
  const node = await ui.page.$(sel);
  if (node && (await node.isVisible())) throw new Error(`${sel} is showing`);
}
// Waits until `sel` shows exactly `text`.
async function textIs(ui, sel, text) {
  await ui.see(sel);
  await ui.page
    .waitForFunction((s, want) => document.querySelector(s)?.textContent === want, { timeout: 5000 }, sel, text)
    .catch(async () => {
      throw new Error(`${sel} shows "${await ui.page.$eval(sel, (el) => el.textContent)}", not "${text}"`);
    });
}
// Folder sizes never arrive: the agent is still counting.
const stillCounting = (ui) =>
  ui.page.evaluate(() => {
    const real = window.fetch;
    window.fetch = (url, opts) => (String(url).endsWith("/folders/size") ? new Promise(() => {}) : real(url, opts));
  });
// Folder sizes arrive SLOW_COUNT ms late.
const SLOW_COUNT = 1500;
const slowCounting = (ui) =>
  ui.page.evaluate((ms) => {
    const real = window.fetch;
    window.fetch = (url, opts) =>
      String(url).endsWith("/folders/size") ? new Promise((done) => setTimeout(done, ms)).then(() => real(url, opts)) : real(url, opts);
  }, SLOW_COUNT);
const meta = (id) => `.folder-card:has(#${id}) .folder-card-meta`;

// A stick with `n` backups made on another computer; this computer has one backup elsewhere.
const OTHER_PASS = "the other laptop's passphrase";
const foundDrive = (f, n, extra = {}) => ({
  "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY })], newDrive: true, unknown: n, ...extra }),
  "GET /devices": f.usb(),
});
// Throws unless the drive-found screen is up with `n` in its title and the three choices.
async function driveFound(ui, n, lang = "en") {
  const s = i18n(lang).strings;
  const want = [
    ["#drive-found-drive", s.drive_plugged_in.replace("{{name}}", "SanDisk Ultra")],
    ["#drive-found-title", s[`drive_found_title_${new Intl.PluralRules(lang).select(n)}`].replace("{{count}}", n)],
    ["#found-restore .found-choice-name", s.get_files_back],
    ["#found-continue .found-choice-name", s.continue_a_backup_here],
    ["#found-new .found-choice-name", s.start_a_new_backup],
  ];
  await ui.see("#drive-found:not(.hidden)");
  for (const [sel, text] of want) {
    const got = await ui.page.$eval(sel, (el) => el.textContent);
    if (got !== text) throw new Error(`${sel} says "${got}", not "${text}"`);
  }
}

const bigPictures = (body) => (body.path === "~/Pictures" ? { bytes: 24e9, files: 31200, complete: true } : FOLDER_SIZES[body.path]);
const LONG_BACKUP = "Grandma's photo archive from the summer house, 1998 to 2024";
const LONG_DRIVE = "SanDisk Extreme PRO USB 3.2 Solid State Flash Drive 1TB Black";

// --- The states --------------------------------------------------------------------------
// name: file name (target/gallery/<name>.png). lang, dark, size [w, h]: optional.
// api(f): answers that differ from baseApi. go(ui): reaches the screen; fails when it can't.

const states = [
  {
    name: "home-no-backups",
    go: (ui) => ui.see("#home-empty:not(.hidden)"),
  },
  {
    name: "home-waiting-for-drive",
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { last: NOW - 3 * DAY })],
        lastRun: f.run("Success", f.t("everything_saved"), 3 * DAY),
      }),
    }),
    go: (ui) => ui.see(".backup-card.away .badge.muted"),
  },
  {
    name: "home-waiting-overdue",
    api: (f) => ({
      "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 12 * DAY })] }),
    }),
    go: (ui) => ui.see(".backup-card.away .badge.warn"),
  },
  { name: "home-up-to-date", api: homeUpToDate, go: (ui) => ui.see(".backup-card.ready .badge.ok") },
  {
    name: "home-backing-up",
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - DAY })],
        running: { b1: f.progress(42, 1312, 3120) },
        lastRun: f.run("Success", f.progress(42, 1312, 3120).message, null, "BackingUp"),
      }),
      "GET /devices": f.usb(),
    }),
    go: (ui) => ui.see(".backup-card.running .meter-bar"),
  },
  {
    // Just started: the agent lists it as running before it reports any progress.
    name: "home-backing-up-starting",
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - DAY })],
        running: { b1: undefined },
      }),
      "GET /devices": f.usb(),
    }),
    go: (ui) => ui.see(".backup-card.running .badge.accent"),
  },
  {
    // Two drives plugged in; a backup runs on the other one, so this card can still start its own.
    name: "home-other-drive-busy",
    api: (f) => {
      const status = f.status({
        backups: [
          f.backup("b1", "Family laptop", { connected: true, last: NOW - DAY }),
          f.backup("b2", "Work documents", { connected: true, last: NOW - 2 * DAY }),
        ],
        running: { b2: f.progress(30, 400, 1330) },
      });
      status.drive.instance_ids = ["b1"];
      return { "GET /status": status, "GET /devices": f.usb() };
    },
    go: (ui) => ui.see('.backup-card.ready[data-drive-id="b1"] .btn.primary:not([disabled])'),
  },
  {
    name: "home-problem",
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { last: NOW - 9 * DAY })],
        lastRun: f.run("Failed", f.t("unplugged_during_backup"), 3600),
      }),
    }),
    go: (ui) => ui.see(".backup-card.problem .badge.danger"),
  },
  {
    // Its files didn't come back right in the last restore check: a problem card whose Try
    // again runs the check again.
    name: "home-restore-check-failed",
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600, test: { epoch: NOW - 3000, ok: false } })],
        lastRun: f.run("Success", f.t("everything_saved"), 3600),
      }),
      "GET /devices": f.usb(),
    }),
    go: async (ui) => {
      await ui.see(".backup-card.problem .badge.danger");
      await ui.see(".backup-card.problem .card-actions .btn.primary:not([disabled])");
    },
  },
  {
    // The last restore check passed: the card says so, also after a restart.
    name: "home-restore-works",
    api: (f) => ({
      "GET /status": upToDate(f, { backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600, test: { epoch: NOW - 3000, ok: true } })] }),
      "GET /devices": f.usb(),
    }),
    go: (ui) => ui.see(".backup-card.ready .badge.ok"),
  },
  {
    // Two backups on one drive; the failed run is the second one's. Fails if the cards ignore
    // which backup each run was: then the first card turns into a problem too.
    name: "home-problem-second-backup",
    api: (f) => ({
      "GET /status": f.status({
        backups: [
          f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY }),
          f.backup("b2", "Work documents", { connected: true, last: NOW - 5 * DAY, folders: ["Documents", "Invoices"] }),
        ],
        lastRun: f.run("Failed", f.t("unplugged_during_backup"), 3600, "Completed", "b2"),
      }),
      "GET /devices": f.usb(),
    }),
    go: async (ui) => {
      await ui.see('.backup-card.problem[data-drive-id="b2"] .badge.danger');
      await ui.see('.backup-card.ready[data-drive-id="b1"] .badge.ok');
    },
  },
  {
    name: "home-three-backups",
    api: (f) => ({
      "GET /status": f.status({
        backups: threeBackups(f),
        running: { b2: f.progress(63, 840, 1330) },
        lastRun: f.run("Success", f.progress(63, 840, 1330).message, null, "BackingUp", "b2"),
      }),
      "GET /devices": f.usb(),
    }),
    go: (ui) => ui.see('.backup-card.running[data-drive-id="b2"] ~ .backup-card.away'),
  },
  {
    name: "home-low-space",
    api: (f) => ({ "GET /status": upToDate(f, { free: 2.1e9 }), "GET /devices": f.usb() }),
    go: (ui) => ui.see("#drive-strip.low"),
  },
  {
    name: "home-new-drive",
    api: (f) => ({
      "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY })], newDrive: true }),
      "GET /devices": f.usb(),
    }),
    go: (ui) => ui.see("#drive-strip:not(.hidden) #eject-drive"),
  },
  { name: "drive-found-1", api: (f) => foundDrive(f, 1), go: (ui) => driveFound(ui, 1) },
  { name: "drive-found-3", api: (f) => foundDrive(f, 3), go: (ui) => driveFound(ui, 3) },
  {
    // First run with such a stick: this screen, not setup.
    name: "drive-found-first-run",
    api: (f) => ({ ...foundDrive(f, 2), "GET /status": f.status({ firstRun: true, newDrive: true, unknown: 2 }) }),
    go: (ui) => driveFound(ui, 2),
  },
  {
    // Not now: home, and the screen stays away while the stick stays plugged in.
    name: "drive-found-not-now",
    api: (f) => foundDrive(f, 3),
    go: async (ui) => {
      await driveFound(ui, 3);
      await ui.click("#found-not-now");
      await ui.see("#dashboard:not(.hidden) #drive-strip:not(.hidden)");
      await ui.page.evaluate(() => fetchStatus());
      if (await ui.page.$("#drive-found:not(.hidden)")) throw new Error("the screen came back");
    },
  },
  {
    // Continue: the passphrase adopts the backup it opens (no new_instance); home then lists it
    // and tells which computer backed up what to it.
    name: "drive-found-continue",
    api: (f) => ({
      ...foundDrive(f, 3),
      "POST /drives/setup": (body, api) => {
        const want = {
          mount_path: MOUNT,
          label: null,
          backup_sources: null,
          passphrase: PASS,
          remember_passphrase: true,
          paranoid_mode: false,
        };
        if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
        api["GET /status"] = f.status({
          backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY }), f.backup("b4", "Old laptop", { connected: true, last: NOW - 9 * DAY })],
        });
        return {
          drive_id: "b4",
          repository_id: "r4",
          existing: true,
          previous_computers: [{ host: "old-laptop", last_backup: new Date((NOW - 9 * DAY) * 1000).toISOString(), folders: ["/home/ana/Documents", "/home/ana/Pictures"] }],
          joined: false,
          added_folders: [],
        };
      },
    }),
    go: async (ui) => {
      await driveFound(ui, 3);
      await ui.click("#found-continue");
      await ui.type("#modal-passphrase", PASS);
      await ui.click("#modal-confirm");
      await ui.see('#dashboard:not(.hidden) .backup-card[data-drive-id="b4"]');
      await ui.page.waitForFunction(
        () => !document.getElementById("modal-overlay").classList.contains("hidden") && document.getElementById("modal-body").textContent.includes("old-laptop"),
        { timeout: 5000 }
      );
      if (await ui.page.$("#drive-found:not(.hidden)")) throw new Error("the screen came back");
    },
  },
  {
    // Get files back: the passphrase opens that backup for restoring only, straight into Restore.
    name: "drive-found-get-files-back",
    api: (f) => getFilesBackApi(f),
    go: async (ui) => {
      await getFilesBack(ui);
      await notShown(ui, "#restore-show-older");
    },
  },
  {
    // Continue with a passphrase this computer already uses: the backups join, no folder is
    // added (the request carries none), and the dialog says so.
    name: "drive-found-continue-join",
    api: (f) => ({
      ...foundDrive(f, 1),
      "POST /drives/setup": (body, api) => {
        const want = { mount_path: MOUNT, label: null, backup_sources: null, passphrase: PASS, remember_passphrase: true, paranoid_mode: false };
        if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
        api["GET /status"] = f.status({ backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY })] });
        return { drive_id: "b1", repository_id: "r1", existing: true, previous_computers: [], joined: true, added_folders: [] };
      },
      "POST /backup/run": (body) => (JSON.stringify(body) === JSON.stringify({ drive_id: "b1", passphrase: null }) ? {} : undefined),
    }),
    go: async (ui) => {
      await driveFound(ui, 1);
      await ui.click("#found-continue");
      await ui.type("#modal-passphrase", PASS);
      await ui.click("#modal-confirm");
      const want = i18n("en").strings.joined_nothing_added.replace("{{name}}", "Family laptop");
      await ui.page.waitForFunction(
        (text) => !document.getElementById("modal-overlay").classList.contains("hidden") && document.getElementById("modal-body").textContent === text,
        { timeout: 5000 },
        want
      );
    },
  },
  {
    // A backup opened with Get files back has no card: its ⋯ menu in the restore header offers
    // only its restore check, its passphrase sheet and Forget.
    name: "restore-only-menu",
    api: (f) => getFilesBackApi(f),
    go: async (ui) => {
      await getFilesBack(ui);
      await ui.click("#restore-only-menu .card-more-wrap > button");
      await menuIs(ui, "#restore-only-menu", ["check_restore_works", "print_passphrase_sheet_dots", "-", "forget_on_this_computer"]);
    },
  },
  {
    // After Get files back, the other computer's passphrase stays with that backup: Back up now
    // on this computer's own backup sends none (the fixture answers nothing else).
    name: "drive-found-get-files-back-then-back-up",
    api: (f) => ({
      ...foundDrive(f, 3),
      "POST /drives/setup": (body) =>
        body.restore_only && body.passphrase === OTHER_PASS
          ? { drive_id: "c7", repository_id: "r7", existing: true, previous_computers: [], joined: false, added_folders: [] }
          : undefined,
      "POST /snapshots": (body, api) => {
        if (JSON.stringify(body) !== JSON.stringify({ drive_id: "c7", passphrase: OTHER_PASS })) return undefined;
        // The other computer's drive goes; this computer's own drive comes in.
        api["GET /status"] = f.status({ backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY })] });
        return { snapshots: [{ id: "snapc", time: new Date((NOW - 30 * DAY) * 1000).toISOString(), hostname: "old-laptop", tags: null, paths: ["/home/ana/Documents"] }] };
      },
      "POST /snapshots/stats": { total_size: 4.1e8, total_file_count: 512 },
      "POST /backup/run": (body, api) => {
        if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1", passphrase: null })) return undefined;
        api["GET /status"] = f.status({
          backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY })],
          running: { b1: f.progress(5, 66, 1330) },
        });
        return {};
      },
    }),
    go: async (ui) => {
      await driveFound(ui, 3);
      await ui.click("#found-restore");
      await ui.type("#modal-passphrase", OTHER_PASS);
      await ui.click("#modal-confirm");
      await ui.see('.restore-version[aria-pressed="true"]');
      await ui.click("#home-btn");
      await ui.click('.backup-card[data-drive-id="b1"] .card-actions .btn.primary');
      await ui.see('.backup-card.running[data-drive-id="b1"]');
    },
  },
  {
    // Start new: setup on step 1 with this stick picked.
    name: "drive-found-new-backup",
    api: (f) => foundDrive(f, 3),
    go: async (ui) => {
      await driveFound(ui, 3);
      await ui.click("#found-new");
      await ui.see('.setup-step[data-step="0"]:not(.hidden) input[value="/dev/sdb1"]:checked');
    },
  },
  {
    // Start new, the whole walk-through: the setup request asks for a separate backup.
    name: "drive-found-new-backup-done",
    api: (f) => ({
      ...foundDrive(f, 3),
      "POST /drives/setup": (body, api) => {
        const want = {
          mount_path: MOUNT,
          label: "Family laptop",
          backup_sources: [
            { label: "Documents", path: "~/Documents" },
            { label: "Pictures", path: "~/Pictures" },
            { label: "Desktop", path: "~/Desktop" },
          ],
          passphrase: PASS,
          remember_passphrase: true,
          paranoid_mode: false,
          new_instance: true,
        };
        if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
        api["GET /status"] = f.status({ backups: [f.backup("b1", "Family laptop", { connected: true, last: null })], unknown: 3 });
        return { drive_id: "b1", repository_id: "r1", existing: false, previous_computers: [], joined: false, added_folders: [] };
      },
      "POST /backup/run": firstBackup(f, PASS, { unknown: 3 }),
    }),
    // With the user's own passphrase this time: the request and step 4 carry it, not the suggestion.
    go: async (ui) => {
      await driveFound(ui, 3);
      await ui.click("#found-new");
      await ui.see('.setup-step[data-step="0"]:not(.hidden) input[value="/dev/sdb1"]:checked');
      await ui.click("#setup-next");
      await ui.type("#setup-name", "Family laptop");
      await ui.click("#setup-next");
      await textIs(ui, "#pass-words", SUGGESTED[0]);
      await ui.click("#pass-use-own");
      await ui.type("#passphrase", PASS);
      await ui.type("#passphrase-confirm", PASS);
      await ui.click("#setup-next");
      await textIs(ui, "#setup-save:not(.hidden) #sheet-preview-pass", PASS);
    },
  },
  {
    name: "home-menu-open",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f) }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await openMenu(ui);
      await focusIs(ui, '.backup-card[data-drive-id="b2"] .card-menu-item');
      await menuIs(ui, '.backup-card[data-drive-id="b2"]', MENU);
    },
  },
  {
    name: "home-menu-escape",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f) }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await openMenu(ui);
      await ui.page.keyboard.press("Escape");
      await ui.page.waitForSelector('.backup-card[data-drive-id="b2"] .card-menu.hidden', { timeout: 5000 });
      await focusIs(ui, '.backup-card[data-drive-id="b2"] .card-more-wrap button');
    },
  },
  {
    name: "home-menu-rename",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/update": (body, api) => {
        if (body.drive_id !== "b2") return undefined;
        const backups = threeBackups(f);
        backups[1].label = body.label;
        api["GET /status"] = f.status({ backups });
        return {};
      },
    }),
    go: async (ui) => {
      await openMenu(ui);
      // Up from the first entry wraps to Delete; two more up is Rename.
      for (let i = 0; i < 3; i++) await ui.page.keyboard.press("ArrowUp");
      await ui.page.keyboard.press("Enter");
      await ui.type("#modal-rename-input", "Work laptop");
      await ui.click("#modal-confirm");
      await ui.page.waitForFunction(
        () => document.querySelector('.backup-card[data-drive-id="b2"] .card-name')?.textContent === "Work laptop",
        { timeout: 5000 }
      );
    },
  },
  {
    // Folders… with the mouse (Safari focus rules), untick Documents, save.
    name: "home-menu-mouse-folders",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/update": (body) => (body.drive_id === "b2" ? {} : undefined),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 1);
      await ui.click("#edit-folders-overlay:not(.hidden) #edit-folders-docs");
      await ui.click("#edit-folders-save");
      await ui.page.waitForSelector("#edit-folders-overlay.hidden", { timeout: 5000 });
    },
  },
  {
    // Save drive details: the folder picker answers ~/Desktop.
    name: "home-menu-save-details",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /recovery-kit": (body) => (body.drive_id === "b2" ? {} : undefined),
    }),
    go: async (ui) => {
      await ui.page.evaluate(() => {
        window.__TAURI__ = { core: { invoke: async () => "/home/user/Desktop" } };
      });
      await mouseMenuItem(ui, 9);
      await ui.see("#toast:not(.hidden)");
    },
  },
  {
    name: "home-menu-forget",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/discontinue": (body, api) => (body.drive_id === "b2" ? withoutB2(f, api) : undefined),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 12);
      await ui.type("#modal-discontinue-input", "Work documents");
      await ui.click("#modal-confirm");
      await b2Gone(ui);
    },
  },
  {
    name: "home-menu-delete",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/delete-backup": (body, api) => (body.drive_id === "b2" ? withoutB2(f, api) : undefined),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 13);
      await ui.type("#modal-discontinue-input", "Work documents");
      await ui.click("#modal-confirm");
      await b2Gone(ui);
    },
  },
  {
    // Folders… in the app: Add folder opens the folder picker (no typed paths), and More options
    // holds which files to back up or skip.
    name: "home-menu-folders-more",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f) }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await picker(ui, "/home/ana/Recipes");
      await mouseMenuItem(ui, 1);
      await ui.click("#edit-folders-add");
      await ui.see("#edit-folders-custom-list .chip");
      await ui.click(".more-options summary");
      await ui.page.waitForFunction(() => document.getElementById("edit-folders-exclude").value === "node_modules, *.tmp", { timeout: 5000 });
      await ui.type("#edit-folders-include", "*.pdf, *.docx");
    },
  },
  {
    // Cleanup of old versions: one day count changed saves at once ("✓ Saved"), the whole rule
    // for the second backup only.
    name: "home-menu-cleanup",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/update": b2Options({
        retention: { enabled: true, keep_last: 0, keep_daily: 14, keep_weekly: 4, keep_monthly: 12, keep_yearly: 0, min_snapshots: 3 },
      }),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 2);
      await ui.type("#opt-keep-daily", "14");
      await ui.page.keyboard.press("Tab");
      await textIs(ui, "#options-saved", i18n("en").strings.settings_saved);
    },
  },
  {
    // Two numbers changed in a row, before the first answer: the second save keeps the first.
    name: "home-menu-cleanup-two",
    api: (f) => {
      const rule = (daily, weekly) => ({
        retention: { enabled: true, keep_last: 0, keep_daily: daily, keep_weekly: weekly, keep_monthly: 12, keep_yearly: 0, min_snapshots: 3 },
      });
      return {
        "GET /status": f.status({ backups: threeBackups(f) }),
        "GET /devices": f.usb(),
        "POST /drives/update": (body) => b2Options(rule(14, 4))(body) ?? b2Options(rule(14, 8))(body),
      };
    },
    go: async (ui) => {
      await mouseMenuItem(ui, 2);
      await ui.page.$eval("#opt-keep-daily", (el) => {
        el.value = "14";
        el.dispatchEvent(new Event("change"));
        const weekly = document.getElementById("opt-keep-weekly");
        weekly.value = "8";
        weekly.dispatchEvent(new Event("change"));
      });
      await textIs(ui, "#options-saved", i18n("en").strings.settings_saved);
    },
  },
  {
    // A number too big for any sensible rule is refused in plain words; nothing is sent.
    name: "home-menu-cleanup-too-big",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f) }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await mouseMenuItem(ui, 2);
      await ui.type("#opt-keep-daily", "99999999999");
      await ui.page.keyboard.press("Tab");
      await textIs(ui, "#options-error", i18n("en").strings.enter_a_number_up_to.replace("{{max}}", "3650"));
    },
  },
  {
    // A negative number is refused in plain words and nothing is sent (no fixture would answer).
    name: "home-menu-cleanup-negative",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f) }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await mouseMenuItem(ui, 2);
      await ui.type("#opt-keep-weekly", "-2");
      await ui.page.keyboard.press("Tab");
      await textIs(ui, "#options-error", i18n("en").strings.enter_a_number_up_to.replace("{{max}}", "520"));
      await ui.see('#opt-keep-weekly[aria-invalid="true"]');
    },
  },
  {
    // Cleanup with every number at 0 says which rule is left: the 3 newest backups are kept.
    name: "home-menu-cleanup-all-zero",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/update": (body) => (body.drive_id === "b2" && body.options.retention?.enabled ? {} : undefined),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 2);
      for (const p of ["daily", "weekly", "monthly"]) {
        await ui.page.$eval(`#opt-keep-${p}`, (el) => (el.value = ""));
        await ui.type(`#opt-keep-${p}`, "0");
        await ui.page.keyboard.press("Tab");
      }
      await textIs(ui, "#opt-keep-all-zero:not(.hidden)", i18n("en").strings.cleanup_keeps_newest_3);
    },
  },
  {
    // Reminders and automatic backups: the reminder days, then "Ask for it every time".
    name: "home-menu-reminders",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/update": (body) => b2Options({ reminder_days: 3 })(body) ?? b2Options({ remember_passphrase: false })(body),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 3);
      await ui.type("#opt-reminder-days", "3");
      await ui.page.keyboard.press("Tab");
      await textIs(ui, "#options-saved", i18n("en").strings.settings_saved);
      await ui.click('input[name="opt-remember"][value="false"]');
      await ui.see('input[name="opt-remember"][value="false"]:checked');
    },
  },
  {
    // Checks, while the agent checks this backup thoroughly: the button waits, progress shows.
    name: "home-menu-checks-running",
    api: (f) => ({ "GET /status": f.status({ backups: threeBackups(f), thorough: ["b2"] }), "GET /devices": f.usb() }),
    go: async (ui) => {
      await mouseMenuItem(ui, 4);
      await ui.see("#opt-check-progress:not(.hidden)");
      await ui.see("#opt-check-now:disabled");
      await textIs(ui, "#opt-check-now", i18n("en").strings.checking_backup_thoroughly);
    },
  },
  {
    // Check this backup thoroughly, clicked: the agent answers and the result shows in the dialog.
    name: "home-menu-checks-done",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      "POST /drives/check-thoroughly": (body) => (body.drive_id === "b2" ? { outcome: "ok" } : undefined),
    }),
    go: async (ui) => {
      await mouseMenuItem(ui, 4);
      await ui.click("#opt-check-now:not(:disabled)");
      await textIs(ui, "#opt-check-note", i18n("en").strings.thorough_check_ok);
      // The button was disabled while it had focus: focus stayed in the dialog, so Escape works.
      await focusIs(ui, "#options-close");
      await ui.page.keyboard.press("Escape");
      await notShown(ui, "#options-overlay");
    },
  },
  {
    // Checks for a backup whose drive isn't plugged in: the switches still save, the check waits
    // for the drive.
    name: "home-menu-checks-away",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
    }),
    go: async (ui) => {
      await ui.click('.backup-card[data-drive-id="b3"] .card-more-wrap > button');
      await ui.click('.backup-card[data-drive-id="b3"] .card-menu:not(.hidden) .card-menu-item:nth-child(4)');
      await ui.see("#opt-check-now:disabled");
      await ui.see("#opt-check-hint:not(.hidden)");
    },
  },
  {
    name: "home-back-up-from-card",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      // Only a request for the second backup starts it.
      "POST /backup/run": (body, api) => {
        if (body.drive_id !== "b2") return undefined;
        api["GET /status"] = f.status({ backups: threeBackups(f), running: { b2: f.progress(5, 66, 1330) } });
        return {};
      },
    }),
    go: async (ui) => {
      await ui.click('.backup-card[data-drive-id="b2"] .card-actions .btn.primary');
      await ui.see('.backup-card.running[data-drive-id="b2"]');
    },
  },
  {
    name: "home-long-names",
    api: (f) => ({
      "GET /status": f.status({
        backups: [
          f.backup("b1", LONG_BACKUP, {
            connected: true,
            last: NOW - 3600,
            folders: ["Documents", "Scanned letters and certificates from the old filing cabinet"],
          }),
        ],
        lastRun: f.run("Success", f.t("everything_saved"), 3600),
      }),
      "GET /devices": f.usb(LONG_DRIVE),
    }),
    go: (ui) =>
      ui.page.waitForFunction((name) => document.getElementById("drive-strip-name").textContent.includes(name), { timeout: 5000 }, LONG_DRIVE),
  },
  {
    name: "home-restore-from-card",
    api: (f) => ({
      "GET /status": f.status({ backups: threeBackups(f) }),
      "GET /devices": f.usb(),
      // Only the second backup's list has anything in it.
      "POST /snapshots": (body) => ({
        snapshots:
          body.drive_id === "b2"
            ? [{ id: "snap0", time: new Date((NOW - 5 * DAY) * 1000).toISOString(), hostname: "ana-laptop", tags: null, paths: ["/home/ana/Documents"] }]
            : [],
      }),
      "POST /snapshots/stats": { total_size: 1.2e9, total_file_count: 1330 },
    }),
    go: async (ui) => {
      await ui.click('.backup-card[data-drive-id="b2"] .card-actions .btn.secondary');
      await textIs(ui, "#restore-title", "Restore from Work documents");
      await ui.see('.restore-version[aria-pressed="true"]');
    },
  },
  {
    // The first backup finished and the restore check runs: Test restore is busy, last.
    name: "setup-test-restore-running",
    api: (f) => firstRunChecked(f, null),
    go: async (ui) => {
      await reachCheckRows(ui);
      await ui.see("#done-progress .done-row.busy:nth-child(3):last-child");
    },
  },
  {
    // The restore check passed: a done Test restore row, then Your backup works.
    name: "setup-backup-works",
    api: (f) => firstRunChecked(f, { epoch: NOW, ok: true }),
    go: async (ui) => {
      await reachCheckRows(ui);
      await ui.see("#done-progress .done-row.ok:nth-child(3)");
      await ui.see("#done-progress .done-row.ok:nth-child(4):last-child");
    },
  },
  {
    // The restore check failed: a problem row whose Try again runs the check again, with the
    // passphrase just chosen (any other request fails the state), and the row turns busy.
    name: "setup-test-restore-problem",
    api: (f) => ({
      ...firstRunChecked(f, { epoch: NOW, ok: false }),
      "POST /restore/test": (body, api) => {
        if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1", passphrase: SUGGESTED[0] })) return undefined;
        api["GET /status"] = f.status({
          backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 60 })],
          lastRun: f.run("Success", f.t("everything_saved"), 60),
          checking: ["b1"],
        });
        return { result: { epoch: NOW, ok: true } };
      },
    }),
    go: async (ui) => {
      await reachCheckRows(ui);
      await ui.see("#done-progress .done-row.failed:nth-child(3) .btn:not([disabled])");
      const again = ui.page.waitForRequest((r) => r.method() === "POST" && r.url().endsWith("/restore/test"), { timeout: 5000 });
      await ui.click("#done-progress .done-row.failed .btn");
      await again;
      await ui.see("#done-progress .done-row.busy:nth-child(3)");
    },
  },
  {
    // Entry: first run opens setup by itself; with no backup yet, Back has nowhere to go.
    name: "setup-first-run",
    api: firstRun,
    go: async (ui) => {
      await setupDrives(ui);
      await disabled(ui, "#setup-back");
    },
  },
  {
    // Entry: the header's Add backup.
    name: "add-backup",
    api: oneBackup,
    go: async (ui) => {
      await ui.click("#add-backup-btn");
      await setupDrives(ui);
    },
  },
  {
    // Entry: the empty home's Add backup.
    name: "add-backup-from-empty-home",
    api: (f) => ({ "GET /devices": f.usb() }),
    go: async (ui) => {
      await ui.click("#home-empty-add");
      await setupDrives(ui);
    },
  },
  {
    // exFAT works everywhere; NTFS only on Windows; the internal disk is listed but not picked.
    name: "setup-1-drives",
    api: (f) => ({ ...firstRun(f), "GET /devices": f.drives() }),
    go: async (ui) => {
      await ui.see('input[value="/dev/sdb1"]:checked');
      await ui.see(".choice-card .badge.ok");
      await ui.see(".choice-card:nth-child(3) .badge.warn + .badge");
      // Opened drives show their free space; the one not opened yet only its size.
      await textIs(ui, ".choice-card:nth-child(1) .choice-meta", "28.7 GB · 17.0 GB free");
      await textIs(ui, ".choice-card:nth-child(2) .choice-meta", "931.5 GB");
      await textIs(ui, ".choice-card:nth-child(3) .choice-meta", "476.9 GB · 196.0 GB free");
    },
  },
  {
    name: "setup-1-no-drive",
    api: (f) => ({ ...firstRun(f), "GET /devices": { devices: [] } }),
    go: async (ui) => {
      await ui.see('.setup-step[data-step="0"]:not(.hidden) .setup-hint');
      await disabled(ui, "#setup-next");
    },
  },
  {
    // "Erase a drive first…" opens the erase box; Continue still waits for ERASE.
    name: "setup-1-erase",
    api: (f) => ({ ...firstRun(f), "GET /devices": f.drives() }),
    go: async (ui) => {
      await ui.click('input[value="/dev/sdc1"]');
      await ui.click("#setup-erase-link");
      await ui.see("#erase-option:checked");
      await ui.click("#setup-next");
      await ui.click("#modal-overlay:not(.hidden) #modal-confirm");
      await ui.see("#setup-erase:not(.hidden) #erase-phrase");
    },
  },
  {
    name: "setup-1-long-drive-name",
    api: (f) => ({ ...firstRun(f), "GET /devices": f.usb(LONG_DRIVE) }),
    go: setupDrives,
  },
  {
    // Each folder's size and file count; the ticked ones against the stick's free space.
    name: "setup-2-folders",
    api: firstRun,
    go: async (ui) => {
      await setupFolders(ui);
      await textIs(ui, meta("src-docs"), "2.1 GB · 1,830 files");
      await textIs(ui, meta("src-pics"), "9.4 GB · 12,400 files");
      await textIs(ui, "#setup-space-text", "12.7 GB of 17.0 GB free on SanDisk Ultra");
      await ui.see("#setup-next:not([disabled])");
    },
  },
  {
    // Folder sizes not in yet: the cards appear at once and say so.
    name: "setup-2-counting",
    api: firstRun,
    go: async (ui) => {
      await setupDrives(ui);
      await stillCounting(ui);
      await ui.click("#setup-next");
      await textIs(ui, meta("src-pics"), "Counting…");
      await ui.see("#setup-next:not([disabled])");
    },
  },
  {
    // Continue while still counting waits for the sizes; they fit, so it goes on.
    name: "setup-2-counting-continue",
    api: firstRun,
    go: async (ui) => {
      await setupDrives(ui);
      await slowCounting(ui);
      await ui.click("#setup-next");
      await textIs(ui, meta("src-pics"), "Counting…");
      await ui.click("#setup-next");
      await textIs(ui, "#setup-next", "Counting…");
      await disabled(ui, "#setup-next");
      await ui.see('.setup-step[data-step="2"]:not(.hidden) #pass-words');
    },
  },
  {
    // Continue while still counting, and the sizes that arrive don't fit: stays on step 2 and says so.
    name: "setup-2-counting-does-not-fit",
    api: (f) => ({ ...firstRun(f), "POST /folders/size": bigPictures }),
    go: async (ui) => {
      await setupDrives(ui);
      await slowCounting(ui);
      await ui.click("#setup-next");
      await ui.click("#setup-next");
      await textIs(ui, "#setup-next", "Counting…");
      await textIs(ui, "#setup-fit", "That won't fit on this drive. Untick Pictures (22.4 GB) or choose a bigger drive.");
      await textIs(ui, "#setup-next", "Continue");
      await disabled(ui, "#setup-next");
      await ui.see('.setup-step[data-step="1"]:not(.hidden)');
    },
  },
  {
    // The drive is unplugged during the wait and plugged back in: Continue works again.
    name: "setup-2-counting-unplugged",
    api: firstRun,
    go: async (ui) => {
      await setupDrives(ui);
      await slowCounting(ui);
      await ui.click("#setup-next");
      await ui.click("#setup-next");
      await textIs(ui, "#setup-next", "Counting…");
      await ui.page.evaluate(() => {
        const real = window.fetch;
        window.unplugged = true;
        window.fetch = (url, opts) =>
          window.unplugged && String(url).endsWith("/devices") ? Promise.resolve(new Response('{"devices":[]}')) : real(url, opts);
      });
      await ui.see('.setup-step[data-step="0"]:not(.hidden) .setup-hint');
      await ui.page.evaluate(() => (window.unplugged = false));
      await setupDrives(ui);
      await textIs(ui, "#setup-next", "Continue");
      await ui.click("#setup-next");
      await ui.see('.setup-step[data-step="1"]:not(.hidden) #src-docs:checked');
      await ui.click("#setup-next");
      await ui.see('.setup-step[data-step="2"]:not(.hidden) #pass-words');
    },
  },
  {
    // Back during the wait, then Continue again: the old wait doesn't move on to step 3.
    name: "setup-2-counting-back",
    api: firstRun,
    go: async (ui) => {
      await setupDrives(ui);
      await slowCounting(ui);
      await ui.click("#setup-next");
      await ui.click("#setup-next");
      await textIs(ui, "#setup-next", "Counting…");
      await ui.click("#setup-back");
      await ui.click("#setup-next");
      await new Promise((done) => setTimeout(done, SLOW_COUNT + 1000));
      await ui.see('.setup-step[data-step="1"]:not(.hidden) #src-docs');
      await textIs(ui, "#setup-next", "Continue");
    },
  },
  {
    // Pictures was too big, then deleted while Aegis was in the background: coming back to the
    // window measures again, it counts as empty and Continue is back on.
    name: "setup-2-folder-deleted",
    api: (f) => ({ ...firstRun(f), "POST /folders/size": bigPictures }),
    go: async (ui) => {
      await setupFolders(ui);
      await ui.see("#setup-fit:not(.hidden)");
      await ui.page.evaluate(() => {
        const real = window.fetch;
        window.fetch = (url, opts) =>
          String(url).endsWith("/folders/size") && JSON.parse(opts.body).path === "~/Pictures"
            ? Promise.resolve(new Response("not a folder", { status: 400 }))
            : real(url, opts);
        window.dispatchEvent(new Event("focus"));
      });
      await ui.page.waitForSelector("#setup-fit.hidden", { timeout: 5000 });
      if (await ui.page.$eval(meta("src-pics"), (el) => el.textContent)) throw new Error("Pictures still shows a size");
      await ui.see("#setup-next:not([disabled])");
    },
  },
  {
    // Pictures is too big for the stick: say so, name it, and keep Continue off.
    name: "setup-2-does-not-fit",
    api: (f) => ({ ...firstRun(f), "POST /folders/size": bigPictures }),
    go: async (ui) => {
      await setupFolders(ui);
      await textIs(ui, "#setup-fit", "That won't fit on this drive. Untick Pictures (22.4 GB) or choose a bigger drive.");
      await ui.see("#setup-space.over");
      await disabled(ui, "#setup-next");
    },
  },
  {
    // Unticking the folder it named makes it fit again.
    name: "setup-2-does-not-fit-unticked",
    api: (f) => ({ ...firstRun(f), "POST /folders/size": bigPictures }),
    go: async (ui) => {
      await setupFolders(ui);
      await ui.see("#setup-fit:not(.hidden)");
      await ui.click("#src-pics");
      await ui.page.waitForSelector("#setup-fit.hidden", { timeout: 5000 });
      await ui.see("#setup-next:not([disabled])");
    },
  },
  { name: "setup-2-added-folder", api: firstRun, go: setupAddedFolder },
  {
    name: "setup-2-nothing-ticked",
    api: firstRun,
    go: async (ui) => {
      await setupFolders(ui);
      for (const id of ["#src-docs", "#src-pics", "#src-desktop"]) await ui.click(id);
      await disabled(ui, "#setup-next");
    },
  },
  {
    // The drive is unplugged on step 2: back to step 1, the folder choices kept.
    name: "setup-1-drive-unplugged",
    api: firstRun,
    go: async (ui) => {
      await setupFolders(ui);
      await ui.click("#src-desktop");
      await ui.page.evaluate(() => {
        const real = window.fetch;
        window.fetch = (url, opts) =>
          String(url).endsWith("/devices") ? Promise.resolve(new Response('{"devices":[]}')) : real(url, opts);
      });
      await ui.see('.setup-step[data-step="0"]:not(.hidden) .setup-hint');
      await disabled(ui, "#setup-next");
      if (await ui.page.$eval("#src-desktop", (el) => el.checked)) throw new Error("the folder choices were reset");
    },
  },
  {
    // Picking the home's own Documents ticks its card instead of adding it twice.
    name: "setup-2-picked-documents",
    api: firstRun,
    go: async (ui) => {
      await setupFolders(ui);
      await ui.click("#src-docs");
      await picker(ui, "/home/ana/Documents");
      await ui.click("#add-folder");
      await ui.see("#src-docs:checked");
      if (await ui.page.$(".folder-card.custom")) throw new Error("Documents was added a second time");
    },
  },
  {
    name: "setup-2-long-name",
    api: firstRun,
    go: async (ui) => {
      await setupFolders(ui);
      await ui.type("#setup-name", LONG_BACKUP);
    },
  },
  { name: "setup-3-passphrase", api: firstRun, go: setupPassphrase },
  {
    // Step 3 opens on a suggestion; "Suggest another" replaces it.
    name: "setup-3-suggested",
    api: firstRun,
    go: async (ui) => {
      await setupPassphrase(ui);
      await ui.see("#pass-strength:not(.hidden)");
      await ui.see("#remember-passphrase:checked");
      await ui.click("#pass-another");
      await textIs(ui, "#pass-words", SUGGESTED[1]);
    },
  },
  {
    // "Use my own passphrase instead": the two fields and the strength meter.
    name: "setup-3-own-passphrase",
    api: firstRun,
    go: async (ui) => {
      await setupPassphrase(ui);
      await ui.click("#pass-use-own");
      if (await ui.page.$("#pass-suggested:not(.hidden)")) throw new Error("the suggestion is still showing");
      await ui.type("#passphrase", PASS);
      await ui.type("#passphrase-confirm", PASS);
      await ui.see("#passphrase-meter-label:not(:empty)");
      await ui.see("#pass-own .passphrase-hint");
    },
  },
  {
    // A second backup set to type the passphrase every time while the first one remembers it:
    // the choice is this backup's own, so setup carries it and nothing app-wide is saved.
    name: "add-backup-ask-every-time",
    api: (f) => ({
      ...oneBackup(f),
      "POST /drives/setup": (body, api) =>
        body.remember_passphrase === false && body.paranoid_mode === false
          ? firstRun(f)["POST /drives/setup"](body, api)
          : undefined,
      "POST /backup/run": firstBackup(f, SUGGESTED[0]),
    }),
    go: async (ui) => {
      await ui.click("#add-backup-btn");
      await setupDrives(ui);
      await ui.click("#setup-next");
      await ui.click("#setup-next");
      await textIs(ui, "#pass-words", SUGGESTED[0]);
      await ui.click("#remember-passphrase");
      const config = [];
      ui.page.on("request", (r) => r.method() === "POST" && r.url().endsWith("/config") && config.push(r));
      await ui.click("#setup-next");
      await ui.see("#setup-save:not(.hidden) #passphrase-saved");
      if (config.length) throw new Error("setup saved app-wide settings");
    },
  },
  {
    // Drive → Folders → Passphrase → Save it. The setup request must carry the stick's mount
    // path, the ticked folders (Desktop unticked, Recipes added), the name and the suggested
    // passphrase; anything else gets no answer and fails the state. Finish stays locked.
    name: "setup-4-finish-disabled",
    api: (f) => ({
      ...firstRun(f),
      "POST /drives/setup": (body, api) => {
        const want = {
          mount_path: MOUNT,
          label: "Family laptop",
          backup_sources: [
            { label: "Documents", path: "~/Documents" },
            { label: "Pictures", path: "~/Pictures" },
            { label: "Recipes", path: "/home/ana/Recipes" },
          ],
          passphrase: SUGGESTED[0],
          remember_passphrase: true,
          paranoid_mode: false,
        };
        if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
        return firstRun(f)["POST /drives/setup"](body, api);
      },
    }),
    go: async (ui) => {
      await setupSaveStep(ui);
      await ui.see("#setup-finish-note:not(.hidden)");
      if (await ui.page.$("#modal-overlay:not(.hidden)")) throw new Error("a dialog opened");
    },
  },
  {
    // Ticking "I have saved my passphrase" unlocks Finish, which goes home.
    name: "setup-4-saved",
    api: firstRun,
    go: async (ui) => {
      await setupSaveStep(ui);
      await ui.click("#passphrase-saved");
      await ui.see("#setup-next:not([disabled])");
      if (await ui.page.$("#setup-finish-note:not(.hidden)")) throw new Error("the hint still shows");
    },
  },
  {
    // Finish goes home, and no passphrase is left on the page.
    name: "setup-4-finished",
    api: firstRun,
    go: async (ui) => {
      await setupSaveStep(ui);
      await ui.click("#passphrase-saved");
      await ui.click("#setup-next:not([disabled])");
      await ui.see('#dashboard:not(.hidden) .backup-card[data-drive-id="b1"]');
      const left = await ui.page.evaluate(() =>
        ["#pass-words", "#sheet-preview-pass"].map((s) => document.querySelector(s).textContent).filter(Boolean)
      );
      if (left.length || (await ui.page.content()).includes(SUGGESTED[0])) throw new Error("the passphrase is still on the page");
    },
  },
  {
    // Add backup on a drive with another computer's backups (after "Not now"): step 3 asks for
    // that backup's passphrase: one field, no suggestion, no confirm field or meter.
    name: "setup-3-continuing",
    api: (f) => foundDrive(f, 3),
    go: async (ui) => {
      await continuingStep3(ui);
      await ui.type("#passphrase", PASS);
    },
  },
  {
    // The passphrase opens that backup (existing): "What happens next", no save step.
    name: "setup-3-continuing-done",
    api: (f) => ({
      ...foundDrive(f, 3),
      "POST /drives/setup": (body, api) => {
        const want = {
          mount_path: MOUNT,
          label: null,
          backup_sources: [
            { label: "Documents", path: "~/Documents" },
            { label: "Pictures", path: "~/Pictures" },
            { label: "Desktop", path: "~/Desktop" },
          ],
          passphrase: PASS,
          remember_passphrase: true,
          paranoid_mode: false,
        };
        if (JSON.stringify(body) !== JSON.stringify(want)) return undefined;
        api["GET /status"] = f.status({
          backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY }), f.backup("b4", "Old laptop", { connected: true, last: NOW - 9 * DAY })],
        });
        return { drive_id: "b4", repository_id: "r4", existing: true, previous_computers: [], joined: false, added_folders: [] };
      },
    }),
    go: async (ui) => {
      await continuingStep3(ui);
      await ui.type("#passphrase", PASS);
      await ui.click("#setup-next");
      // An existing backup: "What happens next", and the save step stays hidden.
      await ui.see("#setup-next-steps:not(.hidden) #setup-summary li");
      await ui.page.waitForSelector("#setup-save.hidden", { timeout: 1000 });
    },
  },
  {
    // The passphrase opens none of the backups and the user wants a separate one: nothing is set
    // up yet, step 3 starts over with a suggestion, and Continue from there makes the new backup.
    name: "setup-3-continuing-separate",
    api: (f) => ({
      ...foundDrive(f, 3),
      "POST /drives/setup": (body, api) => {
        if (!body.new_instance || body.passphrase !== SUGGESTED[0]) return undefined;
        api["GET /status"] = f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 2 * DAY }), f.backup("b5", "Travel backup", { connected: true })] });
        return { drive_id: "b5", repository_id: "r5", existing: false, previous_computers: [], joined: false, added_folders: [] };
      },
      "POST /backup/run": (body) => (body.drive_id === "b5" && body.passphrase === SUGGESTED[0] ? {} : undefined),
    }),
    go: async (ui) => {
      await continuingStep3(ui);
      await ui.page.evaluate(opensNoBackup);
      await ui.type("#passphrase", "abc");
      // Cancel: still the continuing step, the typed passphrase kept to fix.
      for (const answer of ["#modal-cancel", "#modal-confirm"]) {
        await ui.click("#setup-next");
        await ui.click(`#modal-overlay:not(.hidden) ${answer}`);
        await ui.page.waitForSelector("#modal-overlay.hidden", { timeout: 5000 });
        if (answer === "#modal-confirm") continue;
        await continuingStep3Shown(ui);
        if ((await ui.page.$eval("#passphrase", (el) => el.value)) !== "abc") throw new Error("Cancel lost the typed passphrase");
      }
      await textIs(ui, "#pass-words", SUGGESTED[0]);
      await textIs(ui, "#pass-title", i18n("en").strings.lock_it_with_a_passphrase);
      if (await ui.page.$eval("#passphrase", (el) => el.value)) throw new Error("the typed passphrase is still there");
      await ui.click("#setup-next");
      await textIs(ui, "#setup-save:not(.hidden) #sheet-preview-pass", SUGGESTED[0]);
    },
  },
  {
    // Print opens the sheet with the passphrase on it.
    name: "setup-4-print",
    api: (f) => sheetApi(f),
    go: async (ui) => {
      await setupSaveStep(ui);
      await ui.click("#sheet-preview-print");
      await ui.see("#sheet-overlay:not(.hidden)");
      await ui.see("#sheet-print:not(.hidden)");
      await notShown(ui, "#sheet-pdf");
    },
  },
  {
    // Restore opens on the latest version, picked; the versions group by day, the older ones wait
    // behind Show older. Everything goes into a new folder on the Desktop.
    name: "restore-versions",
    inApp: {},
    api: (f) => restoreApi(f),
    go: async (ui) => {
      await openRestoreScreen(ui);
      await textIs(ui, "#restore-show-older", "Show older (3 more)");
      const today = new Date(NOW * 1000).toLocaleDateString("en", { day: "numeric", month: "short", year: "numeric" });
      await textIs(ui, "#restore-where-name", `Restored ${today}`);
      await textIs(ui, "#restore-run", "Restore everything");
      await ui.see("#restore-summary strong");
    },
  },
  {
    // Pick files: two files in Documents ticked (Documents shows half-ticked), a search that finds
    // one more, and a folder the user chose.
    name: "restore-pick-search",
    inApp: {},
    api: (f) => restoreApi(f),
    go: async (ui) => {
      await openRestoreScreen(ui);
      await ui.click("#restore-what-pick");
      await ui.click("#browse-tree > li:first-child .browse-toggle");
      await ui.click("#browse-tree .browse-children li:nth-child(2) label");
      await ui.click("#browse-tree .browse-children li:nth-child(3) label");
      await textIs(ui, "#restore-run", "Restore 2 files");
      await textIs(ui, "#restore-summary strong", "2 files selected");
      await ui.page.waitForFunction(() => document.querySelector("#browse-tree > li:first-child input").indeterminate, { timeout: 5000 });
      await ui.type("#restore-search", "scan");
      await textIs(ui, "#restore-search-note", i18n("en").strings.search_covers_opened);
      await notShown(ui, "#browse-tree > li:nth-child(2)");
      await picker(ui, "/home/ana/Restored files");
      await ui.click("#restore-choose");
      await textIs(ui, "#restore-where-name", "/home/ana/Restored files");
      await ui.see("#restore-desktop");
    },
  },
  {
    // The drive goes while Restore is open: the hint to plug it in, nothing to pick.
    name: "restore-no-drive",
    inApp: {},
    api: (f) =>
      restoreApi(f, {
        "POST /snapshots/stats": (body, api) => {
          api["GET /status"] = f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 3600 })] });
          return { total_size: 2.9e9, total_file_count: 3120 };
        },
      }),
    go: async (ui) => {
      await ui.click('.backup-card[data-drive-id="b1"] .card-actions .btn.secondary');
      await ui.see("#restore-hint:not(.hidden)");
      await ui.page.waitForFunction(() => !document.getElementById("restore-versions").childElementCount, { timeout: 5000 });
      await ui.see("#restore-run:disabled");
    },
  },
  {
    // Restore everything, running: the wait screen with Stop.
    name: "restore-running",
    inApp: {},
    api: (f) => restoreApi(f),
    go: async (ui) => {
      await openRestoreScreen(ui);
      await ui.see("#restore-summary strong");
      await ui.page.evaluate(() => {
        const real = window.fetch;
        window.fetch = (url, opts) => (String(url).endsWith("/v1/restore") ? new Promise(() => {}) : real(url, opts));
      });
      await ui.click("#restore-run");
      await ui.see("#loading-overlay:not(.hidden)");
      await ui.see("#loading-cancel:not(.hidden)");
    },
  },
  {
    name: "home-sr",
    lang: "sr",
    api: (f) => ({ "GET /status": upToDate(f, { language: "sr" }) }),
    go: (ui) => ui.see('html[lang="sr"] .backup-card.ready'),
  },
  {
    name: "home-sr-800x600",
    lang: "sr",
    size: [800, 600],
    api: (f) => ({ "GET /status": upToDate(f, { language: "sr" }) }),
    go: (ui) => ui.see('html[lang="sr"] .backup-card.ready'),
  },
  { name: "home-dark", dark: true, api: homeUpToDate, go: (ui) => ui.see('html[data-theme="dark"] .backup-card') },
  {
    name: "setup-1-drives-dark",
    dark: true,
    api: (f) => ({ ...firstRun(f), "GET /devices": f.drives() }),
    go: (ui) => ui.see('html[data-theme="dark"] .choice-card .badge.ok'),
  },
  {
    name: "setup-2-folders-dark",
    dark: true,
    api: firstRun,
    go: setupAddedFolder,
  },
  { name: "home-800x600", size: [800, 600], api: homeUpToDate, go: seeBackups },
  {
    name: "setup-1-drives-sr-800x600",
    lang: "sr",
    size: [800, 600],
    api: (f) => ({ ...firstRun(f), "GET /status": f.status({ firstRun: true, newDrive: true, language: "sr" }), "GET /devices": f.drives() }),
    go: (ui) => ui.see('html[lang="sr"] .choice-card .badge.ok'),
  },
  {
    name: "drive-found-sr-800x600",
    lang: "sr",
    size: [800, 600],
    api: (f) => foundDrive(f, 3, { language: "sr" }),
    go: (ui) => driveFound(ui, 3, "sr"),
  },
  { name: "drive-found-dark", dark: true, api: (f) => foundDrive(f, 3), go: (ui) => driveFound(ui, 3) },
  {
    name: "setup-2-folders-sr-800x600",
    lang: "sr",
    size: [800, 600],
    api: (f) => ({ ...firstRun(f), "GET /status": f.status({ firstRun: true, newDrive: true, language: "sr" }) }),
    go: setupAddedFolder,
  },
  { name: "setup-3-suggested-sr-800x600", lang: "sr", size: [800, 600], api: (f) => firstRun(f, { language: "sr" }), go: setupPassphrase },
  {
    // The saved box unlocks Finish, so it shows whole above the footer without scrolling.
    name: "setup-4-sr-800x600",
    lang: "sr",
    size: [800, 600],
    api: (f) => firstRun(f, { language: "sr" }),
    go: async (ui) => {
      await setupSaveStep(ui);
      await savedBoxFits(ui);
    },
  },
  { name: "setup-3-suggested-dark", dark: true, api: firstRun, go: setupPassphrase },
  { name: "setup-4-dark", dark: true, api: firstRun, go: setupSaveStep },
  ...require("./states-app")({ reachSaveStep, savedBoxFits, sheetApi, textIs, i18n, restoreApi, NOW }),
];

module.exports = { NOW, states, fixtures, baseApi };
