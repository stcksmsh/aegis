// States of the page as the desktop app shows it (`inApp`): what only the app offers, such as
// Save as PDF. Built from states.js's helpers, which it passes in.

// The file name the desktop app answers Save as PDF with.
const SAVED_PDF = "Family laptop passphrase.pdf";
const inApp = { savedPdf: SAVED_PDF };

module.exports = ({ reachSaveStep, savedBoxFits, sheetApi, textIs, i18n }) => {
  const saved = (lang) => i18n(lang).strings.saved_to_file.replace("{{file}}", SAVED_PDF);
  // Step 4: Save as PDF next to Print, clicked: it says where it saved. `fits` checks the saved
  // box shows whole before and after.
  const saveStep = (lang, fits = async () => {}) => async (ui) => {
    await reachSaveStep(ui);
    await fits(ui);
    await ui.click("#sheet-preview-pdf");
    await textIs(ui, "#sheet-preview-pdf-status", saved(lang));
    await fits(ui);
  };
  return [
    { name: "setup-4-app", inApp, api: (f) => sheetApi(f), go: saveStep("en") },
    { name: "setup-4-app-dark", dark: true, inApp, api: (f) => sheetApi(f), go: saveStep("en") },
    {
      name: "setup-4-app-sr-800x600",
      lang: "sr",
      size: [800, 600],
      inApp,
      api: (f) => sheetApi(f, "sr"),
      go: saveStep("sr", savedBoxFits),
    },
    {
      // The sheet dialog: Print and Save as PDF, clicked.
      name: "sheet-app",
      inApp,
      api: (f) => sheetApi(f),
      go: async (ui) => {
        await reachSaveStep(ui);
        await ui.click("#sheet-preview-print");
        await ui.see("#sheet-overlay:not(.hidden) #sheet-print");
        await ui.click("#sheet-pdf");
        await textIs(ui, "#sheet-pdf-status", saved("en"));
      },
    },
  ];
};
