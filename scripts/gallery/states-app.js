// States of the page as the desktop app shows it (`inApp`): what only the app offers, such as
// Save as PDF. Built from states.js's helpers, which it passes in.

// The file name the desktop app answers Save as PDF with.
const SAVED_PDF = "Family laptop passphrase.pdf";
const inApp = { savedPdf: SAVED_PDF };

// Where each of `sels` sits on the page.
const spots = (ui, sels) =>
  ui.page.evaluate((list) => list.map((s) => JSON.stringify(document.querySelector(s).getBoundingClientRect())), sels);

module.exports = ({ reachSaveStep, savedBoxFits, sheetApi, textIs, i18n, restoreApi, NOW }) => {
  const saved = (lang) => i18n(lang).strings.saved_to_file.replace("{{file}}", SAVED_PDF);
  // Step 4: Save as PDF next to Print, clicked: it says where it saved, and the hint to keep the
  // passphrase safe stays. `fits` checks the saved box shows whole before and after.
  const saveStep = (lang, fits = async () => {}) => async (ui) => {
    await reachSaveStep(ui);
    await fits(ui);
    await ui.click("#sheet-preview-pdf");
    await textIs(ui, "#sheet-preview-pdf-status", saved(lang));
    await ui.see("#sheet-preview-hint");
    await fits(ui);
  };
  // Settings, opened from the top bar: the app-wide choices, the saved update choice ticked and
  // the app's version in the footer.
  const homeApi = (f) => ({ "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { last: NOW - 3600 })] }) });
  const openSettings = async (ui) => {
    await ui.click("#settings-btn");
    await ui.see('#settings:not(.hidden) input[name="update-policy"][value="security"]:checked');
    await ui.see('input[name="look"][value="system"]:checked');
    await textIs(ui, "#about-version", "Aegis 1.1.0");
  };
  return [
    { name: "settings", inApp, api: homeApi, go: openSettings },
    {
      name: "settings-dark",
      dark: true,
      inApp,
      api: homeApi,
      go: async (ui) => {
        await openSettings(ui);
        await ui.see('html[data-theme="dark"] #settings');
      },
    },
    {
      // A new update choice is saved at once: "✓ Saved" shows once the agent took exactly that.
      name: "settings-saved",
      inApp,
      api: (f) => ({
        ...homeApi(f),
        "POST /config": (body) => {
          if (JSON.stringify(body) !== JSON.stringify({ update_policy: "all" })) return undefined;
          const status = homeApi(f)["GET /status"];
          return { ...status, config: { ...status.config, update_policy: "all" } };
        },
      }),
      go: async (ui) => {
        await openSettings(ui);
        await ui.click('input[name="update-policy"][value="all"]');
        await textIs(ui, "#settings-saved", i18n("en").strings.settings_saved);
        await ui.see('input[name="update-policy"][value="all"]:checked');
      },
    },
    {
      // Settings footer in the app: "Having problems? Open log files" next to the version.
      name: "settings-open-logs",
      inApp,
      api: homeApi,
      go: async (ui) => {
        await openSettings(ui);
        await textIs(ui, "#open-logs", i18n("en").strings.open_log_files);
        await ui.click("#open-logs");
      },
    },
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
      // The sheet dialog: Print and Save as PDF, clicked. The buttons stay where they were.
      name: "sheet-app",
      inApp,
      api: (f) => sheetApi(f),
      go: async (ui) => {
        await reachSaveStep(ui);
        await ui.click("#sheet-preview-print");
        await ui.see("#sheet-overlay:not(.hidden) #sheet-print");
        const buttons = ["#sheet-close", "#sheet-pdf", "#sheet-print"];
        const before = await spots(ui, buttons);
        await ui.click("#sheet-pdf");
        await textIs(ui, "#sheet-pdf-status", saved("en"));
        const after = await spots(ui, buttons);
        if (after.join() !== before.join()) throw new Error(`the dialog's buttons moved: ${before} -> ${after}`);
      },
    },
    {
      // A window too short for the screen (the plug-in hint takes room too): the columns keep their
      // height, the screen scrolls, and the bar stays flush with the window bottom.
      name: "restore-short-window",
      size: [900, 540],
      inApp,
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
        await ui.page.waitForFunction(
          () => {
            const cols = [...document.querySelectorAll(".restore-col")];
            const bar = document.querySelector(".restore-bar").getBoundingClientRect();
            const app = document.getElementById("app");
            return app.scrollHeight > app.clientHeight && cols.length === 3 && cols.every((c) => c.getBoundingClientRect().height >= 299) && Math.round(bar.bottom) === window.innerHeight;
          },
          { timeout: 5000 },
        );
      },
    },
  ];
};
