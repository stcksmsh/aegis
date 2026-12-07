// Setup step 2: folder sizes from the agent and whether the ticked folders fit on the drive.
// Loaded before app.js, whose functions these use when called.

// Folder path -> {bytes, files, complete} from the agent, or its pending request.
let folderSizes = new Map();
// Continue was clicked while folders were still being measured.
let waitingForSizes = false;

// "28.7G", as the drive list gives sizes, in bytes.
function sizeBytes(size) {
  const m = String(size || "").match(/^([\d.,]+)\s*([KMGTP]?)/i);
  return m ? parseFloat(m[1].replace(",", ".")) * 1024 ** "BKMGTP".indexOf((m[2] || "B").toUpperCase()) : null;
}

// Measures a folder once per setup and shows the answer when it comes. A folder that can't
// be measured (gone, renamed) counts as empty.
function measureFolder(path) {
  if (folderSizes.has(path)) return;
  const request = fetch(`${API}/folders/size`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ path }),
  })
    .then((res) => (res.ok ? res.json() : null))
    .catch(() => null)
    .then((size) => {
      if (folderSizes.get(path) === request) folderSizes.set(path, size || { bytes: 0, files: 0, complete: true, missing: true });
      renderSetup();
    });
  folderSizes.set(path, request);
}

// What the ticked folders need against the free space on the chosen drive (null: not known,
// the drive isn't opened). A drive setup will erase has all its space free.
function setupSpace(sel) {
  const sizes = setupSources().map((src) => [src, folderSizes.get(src.path)]);
  const known = sizes.filter(([, size]) => size && !(size instanceof Promise));
  const used = known.reduce((n, [, size]) => n + size.bytes, 0);
  const erase = eraseOption.checked || !sel?.partition.fstype;
  const free = !sel ? null : erase ? sel.partition.total_bytes ?? sizeBytes(sel.partition.size || sel.device.size) : sel.partition.free_bytes ?? null;
  const biggest = known.reduce((a, b) => (!a || b[1].bytes > a[1].bytes ? b : a), null);
  return { used, free, biggest, counting: known.length < sizes.length, fits: free == null || used <= free };
}

// Step 2: each folder's size and file count, and whether the ticked ones fit on the drive.
function renderFolderSizes(sel) {
  const metas = document.querySelectorAll("#setup-folders .folder-card-meta");
  [...DEFAULT_SOURCES, ...setupFolders].forEach((src, i) => {
    measureFolder(src.path);
    const size = folderSizes.get(src.path);
    metas[i].textContent =
      size instanceof Promise ? t("counting")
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
