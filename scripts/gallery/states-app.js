// States of the page as the desktop app shows it (`inApp`): what only the app offers, such as
// Save as PDF; a backup's Save recovery passphrase and Change passphrase dialogs; and a backup
// that keeps its old versions after a mass change. Built from states.js's helpers, which it
// passes in.

// The file name the desktop app answers Save as PDF with.
const SAVED_PDF = "Family laptop passphrase.pdf";
const inApp = { savedPdf: SAVED_PDF };

// Where each of `sels` sits on the page.
const spots = (ui, sels) =>
  ui.page.evaluate((list) => list.map((s) => JSON.stringify(document.querySelector(s).getBoundingClientRect())), sels);

// The recovery passphrase the agent makes, the current passphrase typed, and the first
// suggestion (states.js SUGGESTED[0]).
const WORDS = "harbor lantern quiet meadow";
const CURRENT = "maple-orbit-candle-river";
const SUGGESTION = "maple orbit tundra violin";
const MENU_BUTTON = '.backup-card[data-drive-id="b1"] .card-more-wrap > button';

// Throws if `sel` is showing.
async function hidden(ui, sel) {
  if (await (await ui.page.$(sel))?.isVisible()) throw new Error(`${sel} is showing`);
}
// The agent refusing `path` with `status` and `text`: the gallery's stub only answers 200, so
// the page's fetch answers that route itself.
const refuse = (ui, path, status, text) =>
  ui.page.evaluate(
    (p, s, body) => {
      const real = window.fetch;
      window.fetch = (url, opts) => (String(url).endsWith(p) ? Promise.resolve(new Response(body, { status: s })) : real(url, opts));
    },
    path,
    status,
    text
  );
// Opens item `n` of the backup's ⋯ menu: 7 is Save recovery passphrase…, 8 Change passphrase….
async function openKeyItem(ui, n) {
  await ui.click(MENU_BUTTON);
  await ui.click(`.card-menu:not(.hidden) .card-menu-item:nth-child(${n})`);
  await ui.see("#key-overlay:not(.hidden) #key-title");
}

module.exports = ({ reachSaveStep, savedBoxFits, sheetApi, textIs, i18n, restoreApi, NOW }) => {
  const saved = (lang) => i18n(lang).strings.saved_to_file.replace("{{file}}", SAVED_PDF);
  const S = i18n("en").strings;
  // One backup, its drive plugged in. `recovery`: this computer made a recovery passphrase
  // for it; `remember`: its passphrase is remembered; `routes`: more answers.
  const keyApi = (f, { recovery = false, remember = true, routes = {} } = {}) => {
    const b = f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600 });
    const backup = { ...b, recovery_passphrase: recovery, options: { ...b.options, remember_passphrase: remember } };
    return { "GET /status": f.status({ backups: [backup] }), ...routes };
  };
  // One backup, its drive plugged in, held after a mass change (`held`); `lastRun` its last run.
  const holdStatus = (f, { held = true, lastRun = null } = {}) => {
    const b = f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * 86400 });
    return f.status({ backups: [{ ...b, options: { ...b.options, cleanup_hold: held } }], lastRun });
  };
  const HOLD = '.backup-card[data-drive-id="b1"] .card-hold';
  // Answers `answer` only to a request of exactly `want`.
  const exactly = (want, answer) => (body) => (JSON.stringify(body) === JSON.stringify(want) ? answer : undefined);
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
    {
      // Many files changed at the last backup: the card says old versions are kept, with
      // Everything is fine and Restore files.
      name: "home-hold",
      api: (f) => ({ "GET /status": holdStatus(f) }),
      go: async (ui) => {
        await textIs(ui, `${HOLD} p`, S.cleanup_hold_body);
        await ui.see(`${HOLD} .btn:nth-of-type(2):not([disabled])`);
      },
    },
    { name: "home-hold-dark", dark: true, api: (f) => ({ "GET /status": holdStatus(f) }), go: (ui) => ui.see(`html[data-theme="dark"] ${HOLD}`) },
    {
      // Held, and the drive almost full: the backup stopped instead of deleting old versions.
      name: "home-hold-drive-full",
      api: (f) => ({ "GET /status": holdStatus(f, { lastRun: f.run("Failed", f.t("kept_old_versions_drive_full"), 600) }) }),
      go: async (ui) => {
        await textIs(ui, ".backup-card.problem .card-sentence", S.kept_old_versions_drive_full);
        await ui.see(HOLD);
      },
    },
    {
      // Everything is fine: fails unless the request names the backup; the warning goes away.
      name: "home-hold-confirmed",
      api: (f) => ({
        "GET /status": holdStatus(f),
        "POST /drives/confirm-changes": (body, api) => {
          if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1" })) return undefined;
          api["GET /status"] = holdStatus(f, { held: false });
          return { status: "confirmed" };
        },
      }),
      go: async (ui) => {
        await ui.click(`${HOLD} .btn`);
        await ui.page.waitForFunction((sel) => !document.querySelector(sel), { timeout: 5000 }, HOLD);
        await ui.see('.backup-card.ready[data-drive-id="b1"]');
      },
    },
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
    {
      // A backup's ⋯ menu: Save recovery passphrase… and Change passphrase… right after Print
      // passphrase sheet….
      name: "home-menu-passphrase",
      api: (f) => keyApi(f),
      go: async (ui) => {
        await ui.click(MENU_BUTTON);
        await ui.see(".card-menu:not(.hidden)");
        const got = await ui.page.$$eval(".card-menu:not(.hidden) .card-menu-item", (els) => els.slice(5, 8).map((e) => e.textContent));
        const want = ["print_passphrase_sheet_dots", "save_recovery_passphrase_dots", "change_passphrase_dots"].map((k) => S[k]);
        if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`menu shows ${JSON.stringify(got)}, not ${JSON.stringify(want)}`);
      },
    },
    {
      // Save recovery passphrase…, remembered, none made before: what it is for, nothing to type.
      name: "recovery-first",
      api: (f) => keyApi(f),
      go: async (ui) => {
        await openKeyItem(ui, 7);
        await ui.see("#key-recovery-lead");
        await hidden(ui, "#key-recovery-replaces");
        await hidden(ui, "#key-current");
      },
    },
    {
      // The same with one made before and the passphrase not remembered: the earlier sheet stops
      // working, and the passphrase is asked for.
      name: "recovery-first-again",
      api: (f) => keyApi(f, { recovery: true, remember: false }),
      go: async (ui) => {
        await openKeyItem(ui, 7);
        await ui.see("#key-recovery-replaces");
        await ui.see("#key-current");
      },
    },
    {
      // The words, shown once; fails unless the request carries no passphrase (remembered).
      name: "recovery-words",
      api: (f) => keyApi(f, { routes: { "POST /drives/recovery-passphrase": exactly({ drive_id: "b1" }, { passphrase: WORDS, replaced: false }) } }),
      go: async (ui) => {
        await openKeyItem(ui, 7);
        await ui.click("#key-go");
        await textIs(ui, "#key-words", WORDS);
        const lines = await ui.page.$eval("#key-result-lines", (el) => el.textContent);
        if (lines) throw new Error(`the dialog says "${lines}" under the words`);
      },
    },
    {
      // Dark, one made before that couldn't be removed: the quiet line says it still works.
      name: "recovery-words-dark",
      dark: true,
      api: (f) =>
        keyApi(f, { recovery: true, routes: { "POST /drives/recovery-passphrase": exactly({ drive_id: "b1" }, { passphrase: WORDS, replaced: false }) } }),
      go: async (ui) => {
        await openKeyItem(ui, 7);
        await ui.click("#key-go");
        await textIs(ui, "#key-words", WORDS);
        await textIs(ui, "#key-result-lines", S.earlier_recovery_still_works);
        await ui.see('html[data-theme="dark"] #key-words');
      },
    },
    {
      // Its sheet: fails unless asked for with the words and `kind: "recovery"`.
      name: "recovery-sheet",
      inApp,
      api: (f) =>
        keyApi(f, {
          routes: {
            "POST /drives/recovery-passphrase": exactly({ drive_id: "b1" }, { passphrase: WORDS, replaced: true }),
            "POST /drives/passphrase-sheet": exactly(
              { drive_id: "b1", passphrase: WORDS, kind: "recovery" },
              { html: `<!doctype html><html><body><h1>${S.sheet_title_recovery}</h1><b>${S.recovery_passphrase}</b><div class="pass">${WORDS}</div></body></html>` }
            ),
          },
        }),
      go: async (ui) => {
        await openKeyItem(ui, 7);
        await ui.click("#key-go");
        await ui.click("#key-sheet");
        await ui.see("#sheet-overlay:not(.hidden) #sheet-print");
      },
    },
    {
      // Change passphrase…, not remembered: the current passphrase, the new one filled with a
      // suggestion (no second field for it), and the quiet warning.
      name: "change-form",
      api: (f) => keyApi(f, { remember: false }),
      go: async (ui) => {
        await openKeyItem(ui, 8);
        await ui.see("#key-current");
        await ui.page.waitForFunction((want) => document.getElementById("key-new").value === want, { timeout: 5000 }, SUGGESTION);
        await hidden(ui, "#key-confirm");
        await ui.see("#key-change-warning");
      },
    },
    {
      // A suggestion arriving after the user typed their own: what they typed stays.
      name: "change-late-suggestion",
      api: (f) => keyApi(f, { remember: false }),
      go: async (ui) => {
        await ui.page.evaluate(() => {
          const real = window.fetch;
          let release;
          const held = new Promise((r) => (release = r));
          window.releaseSuggestion = release;
          window.fetch = (url, opts) => {
            if (!String(url).endsWith("/passphrase-suggestion")) return real(url, opts);
            return held.then(() => real(url, opts)).then((res) => {
              setTimeout(() => (window.suggestionArrived = true), 100);
              return res;
            });
          };
        });
        await openKeyItem(ui, 8);
        await ui.type("#key-new", CURRENT);
        await ui.page.evaluate(() => window.releaseSuggestion());
        await ui.page.waitForFunction(() => window.suggestionArrived, { timeout: 5000 });
        const value = await ui.page.$eval("#key-new", (el) => el.value);
        if (value !== CURRENT) throw new Error(`the new passphrase field shows "${value}", not what was typed`);
      },
    },
    {
      // A wrong current passphrase: said on that field, the dialog stays.
      name: "change-wrong-passphrase",
      api: (f) => keyApi(f, { remember: false }),
      go: async (ui) => {
        await openKeyItem(ui, 8);
        await refuse(ui, "/drives/change-passphrase", 400, S.wrong_passphrase);
        await ui.type("#key-current", "maple-orbit-candle-rivers");
        await ui.page.waitForFunction(() => document.getElementById("key-new").value !== "", { timeout: 5000 });
        await ui.click("#key-go");
        await textIs(ui, "#key-error", S.wrong_passphrase);
        await ui.see('#key-current[aria-invalid="true"]');
      },
    },
    {
      // The new passphrase equals the current one: the agent's code in plain words, on that field.
      name: "change-same-passphrase",
      api: (f) => keyApi(f, { remember: false }),
      go: async (ui) => {
        await openKeyItem(ui, 8);
        await refuse(ui, "/drives/change-passphrase", 400, "same_passphrase");
        await ui.type("#key-current", CURRENT);
        await ui.type("#key-new", CURRENT);
        await ui.type("#key-confirm", CURRENT);
        await ui.click("#key-go");
        await textIs(ui, "#key-error", S.same_passphrase_error);
        await ui.see('#key-new[aria-invalid="true"]');
      },
    },
    {
      // Changed, typed current passphrase, the recovery one kept: the new passphrase, the
      // recovery line and the line about other computers; fails unless the request carries both.
      name: "change-done-recovery-kept",
      api: (f) =>
        keyApi(f, {
          recovery: true,
          remember: false,
          routes: { "POST /drives/change-passphrase": exactly({ drive_id: "b1", passphrase: CURRENT, new_passphrase: SUGGESTION }, { recovery_kept: true }) },
        }),
      go: async (ui) => {
        await openKeyItem(ui, 8);
        await ui.type("#key-current", CURRENT);
        await ui.page.waitForFunction((want) => document.getElementById("key-new").value === want, { timeout: 5000 }, SUGGESTION);
        await ui.click("#key-go");
        await textIs(ui, "#key-result-lead", S.passphrase_changed);
        await textIs(ui, "#key-words", SUGGESTION);
        await textIs(ui, "#key-result-lines", S.recovery_still_works + S.other_computers_ask_new);
        await ui.see("#key-sheet");
      },
    },
    {
      // Changed on a remembered backup: a confirm step instead of typing, no recovery line, and
      // this computer remembers the new one; fails if the request carries a current passphrase.
      name: "change-done-remembered",
      api: (f) =>
        keyApi(f, { routes: { "POST /drives/change-passphrase": exactly({ drive_id: "b1", new_passphrase: SUGGESTION }, { recovery_kept: false }) } }),
      go: async (ui) => {
        await openKeyItem(ui, 8);
        await hidden(ui, "#key-current");
        await ui.page.waitForFunction((want) => document.getElementById("key-new").value === want, { timeout: 5000 }, SUGGESTION);
        await ui.click("#key-go");
        await ui.see("#key-confirm-text");
        await ui.click("#key-go");
        await textIs(ui, "#key-result-lines", S.computer_remembers_new + S.other_computers_ask_new);
      },
    },
  ];
};
