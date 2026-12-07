// Setup step 2: folder sizes from the agent and whether the ticked folders fit on the drive.
// Loaded before app.js, whose functions these use when called.

// Folder path -> {bytes, files, complete} from the agent's last answer.
let folderSizes = new Map();
// Folder path -> its request still on the way.
let measuring = new Map();
// Continue was clicked while folders were still being measured.
let waitingForSizes = false;
// Bumped by Back, an unplugged drive and a new setup, so a wait that ends after them doesn't move a step.
let sizeWait = 0;

function cancelSizeWait() {
  sizeWait += 1;
  waitingForSizes = false;
}

// Continue on step 2: at once when every ticked folder is measured; while some are still
// counting, wait up to 3 seconds for them, then go on unless what is known doesn't fit.
async function sizesLetContinue() {
  if (waitingForSizes) return false;
  if (!setupSpace(getSelectedPartition()).counting) return true;
  const wait = ++sizeWait;
  waitingForSizes = true;
  renderSetup();
  await Promise.race([Promise.all(measuring.values()), new Promise((done) => setTimeout(done, 3000))]);
  // A cancelled wait was already reset; any other ends the wait, whatever step it is now.
  if (wait !== sizeWait) return false;
  waitingForSizes = false;
  renderSetup();
  return setupStep === 1 && currentView === "setup" && setupSpace(getSelectedPartition()).fits;
}

// "28.7G", as the drive list gives sizes, in bytes.
function sizeBytes(size) {
  const m = String(size || "").match(/^([\d.,]+)\s*([KMGTP]?)/i);
  return m ? parseFloat(m[1].replace(",", ".")) * 1024 ** "BKMGTP".indexOf((m[2] || "B").toUpperCase()) : null;
}

// Measures a folder (again if `again`) and shows the answer when it comes; the last answer
// stays on screen meanwhile. A folder that can't be measured (gone, renamed) counts as empty.
function measureFolder(path, again) {
  if (measuring.has(path) || (folderSizes.has(path) && !again)) return;
  const request = fetch(`${API}/folders/size`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ path }),
  })
    .then((res) => (res.ok ? res.json() : null))
    .catch(() => null)
    .then((size) => {
      if (measuring.get(path) !== request) return;
      measuring.delete(path);
      folderSizes.set(path, size || { bytes: 0, files: 0, complete: true, missing: true });
      renderSetup();
    });
  measuring.set(path, request);
}

// Every folder on step 2 again: on arriving there and when the user comes back to the window,
// since folders may have been deleted, renamed or filled meanwhile.
function measureFolders(again) {
  [...DEFAULT_SOURCES, ...setupFolders].forEach((src) => measureFolder(src.path, again));
}
window.addEventListener("focus", () => {
  if (currentView === "setup" && setupStep === 1) measureFolders(true);
});

// What the ticked folders need against the free space on the chosen drive (null: not known,
// the drive isn't opened). A drive setup will erase has all its space free.
function setupSpace(sel) {
  const sizes = setupSources().map((src) => [src, folderSizes.get(src.path)]);
  const known = sizes.filter(([, size]) => size);
  const used = known.reduce((n, [, size]) => n + size.bytes, 0);
  const erase = eraseOption.checked || !sel?.partition.fstype;
  const free = !sel ? null : erase ? sel.partition.total_bytes ?? sizeBytes(sel.partition.size || sel.device.size) : sel.partition.free_bytes ?? null;
  const biggest = known.reduce((a, b) => (!a || b[1].bytes > a[1].bytes ? b : a), null);
  return { used, free, biggest, counting: known.length < sizes.length, fits: free == null || used <= free };
}

// Step 2: each folder's size and file count, and whether the ticked ones fit on the drive.
function renderFolderSizes(sel) {
  const metas = document.querySelectorAll("#setup-folders .folder-card-meta");
  measureFolders(false);
  [...DEFAULT_SOURCES, ...setupFolders].forEach((src, i) => {
    const size = folderSizes.get(src.path);
    metas[i].textContent =
      !size ? t("counting")
      : size.missing ? ""
      : size.complete ? t("folder_size_files", { count: size.files, files: size.files.toLocaleString(LANG), size: formatBytes(size.bytes) })
      : t("more_than_size", { size: formatBytes(size.bytes) });
  });
  const space = setupSpace(sel);
  document.getElementById("setup-space").classList.toggle("over", !space.fits);
  document.getElementById("setup-space-meter").classList.toggle("hidden", space.free == null);
  document.getElementById("setup-space-bar").style.width = `${space.free ? Math.min(100, (100 * space.used) / space.free) : 100}%`;
  document.getElementById("setup-space-text").textContent =
    space.counting && space.fits
      ? t("counting")
      : space.free == null
      ? t("size_to_back_up", { size: formatBytes(space.used) })
      : t("size_of_free_on", { size: formatBytes(space.used), free: formatBytes(space.free), drive: driveName(sel.device) });
  const fit = document.getElementById("setup-fit");
  fit.textContent = space.fits
    ? ""
    : setupSources().length > 1
      ? t("does_not_fit_untick", { folder: shownLabel(space.biggest[0]), size: formatBytes(space.biggest[1].bytes) })
      : t("does_not_fit_bigger_drive");
  fit.classList.toggle("hidden", space.fits);
}
