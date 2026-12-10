// The passphrase sheet: shown in a dialog, printed, or saved as a PDF (desktop app only).
// Loaded before app.js, whose functions these use when called.

// The sheet's HTML with the passphrase on it, or with a line to write it on. `kind` "recovery"
// titles the passphrase on it as the recovery one.
async function fetchPassphraseSheet(driveId, passphrase, kind = null) {
  const body = passphrase ? { drive_id: driveId, passphrase } : { drive_id: driveId };
  const res = await fetch(`${API}/drives/passphrase-sheet`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(kind ? { ...body, kind } : body),
  });
  if (!res.ok) throw new Error(`passphrase sheet: ${res.status}`);
  return (await res.json()).html;
}

// The desktop app's own commands; none in a plain browser.
const tauriInvoke = () => window.__TAURI__?.core?.invoke;

// Save as PDF needs the desktop app's save dialog: outside it only Print is offered.
for (const id of ["sheet-preview-pdf", "sheet-pdf"]) {
  document.getElementById(id).classList.toggle("hidden", typeof tauriInvoke() !== "function");
}

// The backup's name, for the file name the sheet dialog suggests for the PDF.
let sheetName = "";
let sheetOpener = null;

// The sheet with the passphrase on it (`passphrase`: right after setup or a change, or the
// recovery one with `kind` "recovery") or a line to write it on; `print` opens the print dialog
// as soon as it is shown.
async function openPassphraseSheet(driveId, { passphrase = null, print = false, name = null, kind = null } = {}) {
  try {
    const html = await fetchPassphraseSheet(driveId, passphrase, kind);
    // Shown and printed inside Aegis: opening an .html file depends on whatever app the
    // desktop has picked for it.
    const frame = document.getElementById("sheet-frame");
    frame.onload = print
      ? () => {
          frame.onload = null;
          printSheet();
        }
      : null;
    frame.srcdoc = html;
    sheetName = name ?? ((currentStatus?.trusted_drives || []).find((d) => d.drive_id === driveId)?.label || "");
    document.getElementById("sheet-pdf-status").classList.add("hidden");
    sheetOpener = document.activeElement;
    document.getElementById("sheet-overlay").classList.remove("hidden");
    setBackgroundInert(true);
    document.getElementById("sheet-print").focus();
  } catch (err) {
    console.error(err);
    uiAlert(t("couldn_t_open_the_passphrase_s"));
  }
}

function closePassphraseSheet() {
  document.getElementById("sheet-overlay").classList.add("hidden");
  document.getElementById("sheet-frame").srcdoc = "";
  setBackgroundInert(false);
  // Back where it was opened from, such as the passphrase dialog under it.
  sheetOpener?.focus?.();
  sheetOpener = null;
}

// The sheet in the dialog to the printer. macOS prints it through the system's print panel:
// its web view ignores print() from the page.
async function printSheet() {
  const frame = document.getElementById("sheet-frame");
  const invoke = tauriInvoke();
  if (typeof invoke === "function") {
    try {
      if (await invoke("print_sheet", { html: frame.srcdoc })) return;
    } catch (err) {
      console.error(err);
    }
  }
  frame.contentWindow?.print();
}

let savingPdf = false;

// Asks where to save the sheet (`getHtml`), saves it there as a PDF and says how it went in
// `statusId`. A click while one is being saved is ignored; a cancelled dialog changes nothing.
async function saveSheetPdf(getHtml, name, statusId) {
  if (savingPdf) return;
  savingPdf = true;
  const status = document.getElementById(statusId);
  const show = (text, failed) => {
    status.textContent = text;
    status.classList.toggle("failed", failed);
    status.classList.remove("hidden");
  };
  try {
    const file = await tauriInvoke()("save_sheet_pdf", { html: await getHtml(), name });
    if (file) show(t("saved_to_file", { file }), false);
  } catch (err) {
    // The desktop app answers a failed save with the file's name.
    if (typeof err === "string") show(t("couldn_t_save_file", { file: err }), true);
    else {
      console.error(err);
      show(t("couldn_t_open_the_passphrase_s"), true);
    }
  } finally {
    savingPdf = false;
  }
}

document.getElementById("sheet-close").addEventListener("click", closePassphraseSheet);
document.getElementById("sheet-print").addEventListener("click", printSheet);
document.getElementById("sheet-pdf").addEventListener("click", () =>
  saveSheetPdf(async () => document.getElementById("sheet-frame").srcdoc, sheetName, "sheet-pdf-status")
);
document.getElementById("sheet-overlay").addEventListener("keydown", (e) => {
  if (e.key === "Escape") closePassphraseSheet();
});
