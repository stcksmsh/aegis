// Restore: When (which version), What (everything or picked files), Where (a new folder on the
// Desktop, or a folder the user chooses), then one button. Loaded before app.js, whose functions
// these use when called.

// The backup whose versions show ("" while its drive isn't here), its versions newest first
// (null while loading, false if they couldn't be read), whether the older ones show, and the
// version picked.
let restoreDrive = "";
let restoreVersions = null;
let restoreShowAll = false;
let restoreVersion = null;
// { total_size, total_file_count } of the whole version and of the picked files: null while
// counting, false if that failed.
let restoreAllStats = null;
let restorePickedStats = null;
// The loaded part of the tree by path ({ entry, parent, children, open, li, box, list }), and the
// picked paths (never one under another: a picked folder stands for everything in it).
let restoreNodes = new Map();
let restorePicked = new Set();
// Drops answers that arrive after the version or the picked files changed.
let restoreAsk = 0;
// A folder the user chose, or null for a new folder on the Desktop.
let restoreTarget = null;
// Set false by showView when the user leaves Restore, so coming back reloads the versions and a
// backup made meanwhile shows.
let restoreOpen = false;
const RESTORE_FIRST = 5;

const restoreEl = (id) => document.getElementById(id);
const pickMode = () => document.querySelector("input[name='restore-what']:checked")?.value === "pick";
const under = (path, folder) => path.startsWith(folder + "/");

// A fresh screen: nothing loaded, nothing picked, the Desktop as the place.
function resetRestore() {
  restoreDrive = "";
  restoreVersions = restoreVersion = null;
  restoreShowAll = false;
  restoreTarget = null;
  clearPicked();
  restoreEl("restore-what-all").checked = true;
  renderRestore();
}

function clearPicked() {
  restoreAsk++;
  restoreAllStats = restorePickedStats = null;
  restoreNodes = new Map();
  restorePicked = new Set();
  restoreEl("browse-tree").replaceChildren();
  restoreEl("restore-search").value = "";
}

// On every status: the versions load by themselves once the backup's drive is here, and go
// when it leaves.
function syncRestore(status) {
  const want = restoreOnlyId || pickedInstanceId || status?.drive?.drive_id;
  const d = status?.drive;
  const here = agentOnline && !!status?.restic_available && d?.connected && d.trusted && d.drive_id === want;
  restoreEl("restore-hint").classList.toggle("hidden", !agentOnline || here);
  const name = (status?.trusted_drives || []).find((b) => b.drive_id === want)?.label;
  restoreEl("restore-title").textContent = name ? t("restore_from", { name }) : t("restore_files");
  if (currentView !== "restore") return;
  const id = here ? want : "";
  const reopened = !restoreOpen;
  restoreOpen = true;
  if (id === restoreDrive) {
    if (id && reopened) loadVersions(id);
    return;
  }
  const target = restoreTarget;
  resetRestore();
  restoreTarget = target;
  restoreDrive = id;
  if (id) loadVersions(id);
  renderRestore();
}

// Keeps the version picked (and what was picked in it) when it is still there; otherwise the
// latest. A list already shown stays while the new one loads.
async function loadVersions(id) {
  const keep = restoreVersion;
  if (!restoreVersions) {
    restoreVersions = null;
    renderVersions();
  }
  let result = null;
  try {
    result = await postWithPassphrase("/snapshots", { drive_id: id }, t("enter_your_passphrase_to_see_y"));
  } catch (_) {
    // The agent went away: the banner says so; Try again stays.
  }
  if (id !== restoreDrive) return;
  if (!result?.res.ok) {
    if (result) uiAlert(result.detail || t("couldn_t_load_your_backups_ple"));
    restoreVersions = false;
    return renderVersions();
  }
  const { snapshots } = await result.res.json();
  restoreVersions = (snapshots || []).sort((a, b) => (b.time || "").localeCompare(a.time || ""));
  if (restoreVersions.some((s) => s.id === keep)) return renderVersions();
  if (restoreVersions.length) return pickVersion(restoreVersions[0].id);
  restoreVersion = null;
  clearPicked();
  renderRestore();
}

function renderRestore() {
  renderVersions();
  restoreEl("restore-pick").classList.toggle("hidden", !pickMode());
  // The desktop app's folder picker; a plain browser has none.
  restoreEl("restore-choose").classList.toggle("hidden", typeof folderPicker() !== "function");
  restoreEl("restore-desktop").classList.toggle("hidden", !restoreTarget);
  restoreEl("restore-where-lead").textContent = t(restoreTarget ? "restore_into_folder" : "restore_into_new_folder");
  restoreEl("restore-where-name").textContent = restoreTarget || newFolderName();
  filterTree();
  renderBar();
}

function newFolderName() {
  const date = new Date().toLocaleDateString(LANG, { day: "numeric", month: "short", year: "numeric" });
  return t("restored_folder", { date });
}

// Days between the version's calendar day and today's: 0 today, 1 yesterday.
function daysAgo(time) {
  const day = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  return Math.round((day(new Date()) - day(new Date(time))) / 86400000);
}

// "Today, 14:02" for the list and "today at 14:02" for the bar, or a date for older versions.
function versionWhen(snap) {
  const at = new Date(snap.time);
  const ago = daysAgo(snap.time);
  const time = at.toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit" });
  if (ago <= 1) {
    const today = ago <= 0;
    return {
      label: t(today ? "today_time" : "yesterday_time", { time }),
      from: t(today ? "today_at" : "yesterday_at", { time }),
    };
  }
  const opts = { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" };
  if (ago < 7) opts.weekday = "short";
  if (at.getFullYear() !== new Date().getFullYear()) opts.year = "numeric";
  const label = at.toLocaleString(LANG, opts);
  return { label, from: label };
}

function renderVersions() {
  const list = restoreEl("restore-versions");
  const hadFocus = list.contains(document.activeElement);
  const older = restoreEl("restore-show-older");
  older.classList.add("hidden");
  list.replaceChildren();
  if (!restoreDrive) return;
  if (restoreVersions === null) return list.append(el("p", "muted", t("loading")));
  if (restoreVersions === false) {
    return list.append(
      el("p", "muted", t("couldn_t_load_your_backups_ple")),
      button("btn secondary", t("try_again"), () => loadVersions(restoreDrive))
    );
  }
  if (!restoreVersions.length) return list.append(el("p", "muted", t("no_backups_on_this_drive_yet")));
  const severalComputers = new Set(restoreVersions.map((s) => s.hostname)).size > 1;
  const shown = restoreShowAll ? restoreVersions : restoreVersions.slice(0, RESTORE_FIRST);
  let group = null;
  shown.forEach((snap, i) => {
    const ago = daysAgo(snap.time);
    const g = ago <= 1 ? null : ago < 7 ? "this_week" : "older";
    if (g && g !== group) list.append(el("h3", "restore-group", t(g)));
    group = g;
    const b = button("restore-version", null, () => pickVersion(snap.id));
    b.dataset.id = snap.id;
    b.setAttribute("aria-pressed", String(snap.id === restoreVersion));
    const note = [i === 0 ? t("latest") : "", severalComputers && snap.hostname ? t("computer_name", { name: snap.hostname }) : ""];
    b.append(el("span", "restore-version-when", versionWhen(snap).label), el("span", "restore-version-note", note.filter(Boolean).join(" · ")));
    list.append(b);
  });
  const hidden = restoreVersions.length - shown.length;
  older.textContent = t("show_older", { count: hidden });
  older.classList.toggle("hidden", hidden <= 0);
  if (hadFocus) list.querySelector("[aria-pressed='true']")?.focus();
}

// Another version: what was picked may not be in it, so the picking starts over.
async function pickVersion(id) {
  if (id === restoreVersion) return;
  restoreVersion = id;
  clearPicked();
  renderVersions();
  if (pickMode()) loadTree();
  filterTree();
  renderBar();
  const stats = await fetchStats(id, []);
  if (restoreVersion !== id) return;
  restoreAllStats = stats || false;
  renderBar();
}

// Null when cancelled or refused; throws when the agent is gone (its banner says so).
async function fetchStats(id, paths) {
  const result = await postWithPassphrase(
    "/snapshots/stats",
    { drive_id: restoreDrive, snapshot_id: id, ...(paths.length ? { paths } : {}) },
    t("enter_your_passphrase_to_view")
  );
  return result?.res.ok ? await result.res.json() : null;
}

function loadTree() {
  if (restoreVersion && !restoreEl("browse-tree").childElementCount) loadChildren(null, restoreEl("browse-tree"));
}

async function loadChildren(path, list) {
  const version = restoreVersion;
  list.replaceChildren(el("li", "muted", t("loading")));
  let entries = null;
  try {
    const result = await postWithPassphrase(
      "/snapshots/browse",
      { drive_id: restoreDrive, snapshot_id: version, path },
      t("enter_your_passphrase_to_brows")
    );
    if (result && !result.res.ok) uiAlert(result.detail || t("couldn_t_read_the_contents_of"));
    if (result?.res.ok) entries = (await result.res.json()).entries;
  } catch (_) {
    // The agent went away: the banner says so.
  }
  if (version !== restoreVersion) return;
  list.replaceChildren();
  if (!entries) return;
  if (!entries.length) list.append(el("li", "muted", t("nothing_here")));
  if (path) restoreNodes.get(path).children = entries.map((e) => e.path);
  entries.forEach((entry) => list.append(buildNode(entry, path)));
  refreshBoxes();
  filterTree();
}

function buildNode(entry, parent) {
  const isDir = entry.type === "dir";
  const node = { entry, parent, children: null, open: false, li: el("li", "browse-node"), box: el("input"), list: null };
  restoreNodes.set(entry.path, node);
  const row = el("div", "browse-row");
  if (isDir) {
    const toggle = button("browse-toggle", "▸", async () => {
      node.open = !node.open;
      toggle.textContent = node.open ? "▾" : "▸";
      toggle.setAttribute("aria-expanded", String(node.open));
      filterTree();
      if (node.open && !node.children) await loadChildren(entry.path, node.list);
    });
    toggle.setAttribute("aria-expanded", "false");
    toggle.setAttribute("aria-label", t("show_contents_of", { name: entry.name }));
    row.append(toggle);
  } else {
    row.append(el("span", "browse-toggle-spacer"));
  }
  node.box.type = "checkbox";
  node.box.id = `browse-cb-${restoreNodes.size}`;
  node.box.addEventListener("change", () => togglePick(entry.path, node.box.checked));
  const label = el("label", null, entry.name);
  label.htmlFor = node.box.id;
  row.append(node.box, label);
  if (!isDir && typeof entry.size === "number") row.append(el("span", "muted browse-size", formatBytes(entry.size)));
  node.li.append(row);
  if (isDir) {
    node.list = el("ul", "browse-list browse-children");
    node.li.append(node.list);
  }
  return node.li;
}

function togglePick(path, on) {
  restorePicked.forEach((p) => under(p, path) && restorePicked.delete(p));
  if (on) {
    restorePicked.add(path);
    // A folder whose files are all picked one by one is picked itself.
    for (let p = restoreNodes.get(path).parent; p; p = restoreNodes.get(p).parent) {
      const children = restoreNodes.get(p).children;
      if (!children?.every((c) => restorePicked.has(c))) break;
      children.forEach((c) => restorePicked.delete(c));
      restorePicked.add(p);
    }
  } else if (!restorePicked.delete(path)) {
    // Unticked inside a picked folder: everything else in that folder stays picked.
    let at = path;
    while (at && !restorePicked.has(at)) {
      const parent = restoreNodes.get(at).parent;
      restoreNodes.get(parent)?.children?.forEach((c) => c !== at && restorePicked.add(c));
      at = parent;
    }
    restorePicked.delete(at);
  }
  refreshBoxes();
  countPicked();
}

function refreshBoxes() {
  const picked = [...restorePicked];
  restoreNodes.forEach((node, path) => {
    node.box.checked = picked.some((p) => p === path || under(path, p));
    node.box.indeterminate = !node.box.checked && picked.some((p) => under(p, path));
  });
}

// Files picked one by one are counted here; folders' files by the agent.
async function countPicked() {
  const ask = ++restoreAsk;
  const picked = [...restorePicked].map((p) => restoreNodes.get(p).entry);
  const folders = picked.filter((e) => e.type === "dir").map((e) => e.path);
  const files = picked.filter((e) => e.type !== "dir");
  const own = { total_file_count: files.length, total_size: files.reduce((sum, f) => sum + (f.size || 0), 0) };
  restorePickedStats = folders.length ? null : own;
  renderBar();
  if (!folders.length) return;
  const counted = await fetchStats(restoreVersion, folders);
  if (ask !== restoreAsk) return;
  restorePickedStats = counted && {
    total_file_count: own.total_file_count + counted.total_file_count,
    total_size: own.total_size + counted.total_size,
  };
  renderBar();
}

// Search covers the folders loaded so far; matches show with the folders they are in.
function filterTree() {
  const query = restoreEl("restore-search").value.trim().toLocaleLowerCase(LANG);
  const shown = new Set();
  if (query) {
    restoreNodes.forEach((node, path) => {
      if (!node.entry.name.toLocaleLowerCase(LANG).includes(query)) return;
      for (let p = path; p && !shown.has(p); p = restoreNodes.get(p).parent) shown.add(p);
    });
  }
  restoreNodes.forEach((node, path) => {
    node.li.hidden = !!query && !shown.has(path);
    if (node.list) node.list.hidden = !(node.open || (query && shown.has(path)));
  });
  const partial = [...restoreNodes.values()].some((n) => n.list && !n.children);
  const note = restoreEl("restore-search-note");
  note.textContent = query ? [shown.size ? "" : t("no_files_match"), partial ? t("search_covers_opened") : ""].filter(Boolean).join(". ") : "";
  note.classList.toggle("hidden", !note.textContent);
}

function renderBar() {
  const snap = (restoreVersions || []).find((s) => s.id === restoreVersion);
  const pick = pickMode();
  const stats = pick ? restorePickedStats : restoreAllStats;
  const nothing = pick && !restorePicked.size;
  const summary = restoreEl("restore-summary");
  const run = restoreEl("restore-run");
  summary.replaceChildren();
  run.textContent = pick ? t("restore_files") : t("restore_everything");
  run.disabled = !snap || nothing;
  if (!snap) return;
  if (nothing) return summary.append(t("pick_files_hint"));
  const count = stats ? stats.total_file_count : 0;
  const n = count.toLocaleString(LANG);
  const what = stats === null ? t("counting") : stats ? t(pick ? "files_selected" : "files_count", { count, n }) : "";
  if (pick && stats) run.textContent = t("restore_n_files", { count, n });
  const rest = [stats ? formatBytes(stats.total_size) : "", t("from_when", { when: versionWhen(snap).from })].filter(Boolean);
  if (what) summary.append(el("strong", null, what), ...rest.map((s) => ` · ${s}`));
  else summary.textContent = rest.join(" · ");
}

async function runRestore() {
  const snapshot_id = restoreVersion;
  const place = restoreTarget ? { target_path: restoreTarget } : { new_folder: newFolderName() };
  showLoadingOverlay(t("restoring_your_files_this_can"));
  const stop = restoreEl("loading-cancel");
  stop.classList.remove("hidden");
  let result = null;
  try {
    result = await postWithPassphrase(
      "/restore",
      { drive_id: restoreDrive, snapshot_id, ...place, include_paths: pickMode() ? [...restorePicked] : [] },
      t("enter_your_passphrase_to_resto")
    );
  } catch (_) {
    result = { res: { ok: false, status: 0 }, detail: t("agent_offline") };
  } finally {
    hideLoadingOverlay();
    stop.classList.add("hidden");
  }
  if (!result) return;
  if (!result.res.ok) {
    return uiAlert(result.detail || t("restore_failed_please_try_agai"), result.res.status === 409 ? t("restore_stopped") : t("restore_failed"));
  }
  const { target_path } = await result.res.json();
  await uiAlert(t("restore_done", { folder: target_path }), t("restore_complete"));
  openFolderPath(target_path);
}

function setupRestore() {
  restoreEl("restore-show-older").addEventListener("click", () => {
    restoreShowAll = true;
    renderVersions();
  });
  document.querySelectorAll("input[name='restore-what']").forEach((radio) =>
    radio.addEventListener("change", () => {
      if (pickMode()) loadTree();
      renderRestore();
    })
  );
  restoreEl("restore-search").addEventListener("input", filterTree);
  restoreEl("restore-choose").addEventListener("click", async () => {
    const path = await pickFolder();
    if (path) restoreTarget = path;
    renderRestore();
  });
  restoreEl("restore-desktop").addEventListener("click", () => {
    restoreTarget = null;
    renderRestore();
  });
  restoreEl("restore-run").addEventListener("click", runRestore);
}
