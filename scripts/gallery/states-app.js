// States of the page as the desktop app shows it (`inApp`): what only the app offers, such as
// Save as PDF; a backup's Save recovery passphrase and Change passphrase dialogs; and a backup
// that keeps its old versions after a mass change; a backup that went wrong, with the button
// that fixes it, and Stop. Built from states.js's helpers, which it passes in.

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
  const DAY = 86400;
  // A problem card's main button, and its Report this problem link.
  const PROBLEM_FIX = ".backup-card.problem .card-actions .btn.primary";
  const REPORT_LINK = ".backup-card.problem .card-actions .link-btn";
  // What GET /v1/report answers (plain text: the gallery's stub only answers JSON, so the
  // page's fetch answers it itself).
  const REPORT = [
    "Aegis 1.1.0",
    "System: Linux (Ubuntu 24.04)",
    "Drive: exfat",
    "Backups: 1",
    "Last results: 3f9a1c0b: something_new",
    "",
    "Log (newest last):",
    "2026-03-12T14:50:02Z  INFO Backup started for 3f9a1c0b",
    "2026-03-12T14:50:09Z  WARN can't read \"<home>/Documents/<file>\": permission denied",
    "2026-03-12T14:51:40Z ERROR Backup failed for 3f9a1c0b: exit status 1",
    "",
  ].join("\n");
  const serveReport = (ui) =>
    ui.page.evaluate((text) => {
      const real = window.fetch;
      window.fetch = (url, opts) => (String(url).endsWith("/report") ? Promise.resolve(new Response(text)) : real(url, opts));
    }, REPORT);
  const WROTE = "It stopped after I plugged in my phone.";
  // Settings > Report a problem…: the report in the text box, the user's words written on top.
  const openReportFromSettings = async (ui) => {
    await serveReport(ui);
    await ui.click("#settings-btn");
    await ui.click("#report-problem");
    await reportShown(ui);
  };
  const reportShown = async (ui) => {
    await ui.see("#report-overlay:not(.hidden) #report-text");
    await ui.page.waitForFunction((want) => document.getElementById("report-text").value === `\n\n${want}`, { timeout: 5000 }, REPORT);
    await ui.page.evaluate((wrote) => {
      const box = document.getElementById("report-text");
      box.value = wrote + box.value;
    }, WROTE);
  };
  // POST /v1/report/open answered only when it carries `to` and the text as edited.
  const reportOpen = (to) => (body) => (body.to === to && body.text === `${WROTE}\n\n${REPORT}` ? {} : undefined);
  // Throws unless the screen-reader alert (not shown on screen) says `text`.
  const announced = (ui, text) =>
    ui.page
      .waitForFunction((want) => document.getElementById("problem-announce")?.textContent === want, { timeout: 5000 }, text)
      .catch(() => {
        throw new Error(`the problem wasn't read out as "${text}"`);
      });
  // Throws if `sel` is on the page.
  const notThere = async (ui, sel) => {
    if (await ui.page.$(sel)) throw new Error(`${sel} is on the page`);
  };
  const twoBackups = (f) => [
    f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY }),
    f.backup("b2", "Work documents", { connected: true, last: NOW - 600, folders: ["Documents", "Invoices"] }),
  ];
  const runningApi = (f) => ({
    "GET /status": f.status({
      backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - DAY })],
      running: { b1: f.progress(42, 1312, 3120) },
      lastRun: f.run("Partial", f.progress(42, 1312, 3120).message, null, "BackingUp"),
    }),
    "GET /devices": f.usb(),
  });
  // Backup b1's last run failed with `code`, its card saying `key`: the card shows that sentence
  // and `fix` on its main button; `go` then tries the button.
  const problemState = (name, code, key, fix, go = async () => {}, routes = {}) => ({
    name,
    api: (f) => ({
      "GET /status": f.status({
        backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 3 * DAY })],
        lastRun: f.run("Failed", f.t(key), 600, "Completed", "b1", code),
      }),
      "GET /devices": f.usb(),
      ...routes,
    }),
    go: async (ui) => {
      await textIs(ui, ".backup-card.problem .card-sentence", S[key]);
      await announced(ui, `Family laptop: ${S[key]}`);
      await textIs(ui, PROBLEM_FIX, fix);
      // Report this problem only where Aegis has no fix of its own.
      if (code === "something_new") await textIs(ui, REPORT_LINK, S.report_this_problem);
      else await notThere(ui, REPORT_LINK);
      await go(ui);
    },
  });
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
    await ui.see(`${BETA}:not(:checked):not(:disabled)`);
    await textIs(ui, 'label[for="beta-updates"] .settings-note', S.updates_early_note);
    await ui.see('input[name="look"][value="system"]:checked');
    await textIs(ui, "#about-version", "Aegis 1.1.0");
    await textIs(ui, "#about-stay-safe", S.about_backups_stay_safe);
  };
  const BETA = "#beta-updates";
  // homeApi with these app-wide settings; POST /config takes only a body `accepts` says yes to.
  const configApi = (f, config, accepts = () => false) => {
    const home = homeApi(f)["GET /status"];
    const saved = { ...home, config: { ...home.config, ...config } };
    return {
      "GET /status": saved,
      "POST /config": (body) => (accepts(body) ? { ...saved, config: { ...saved.config, ...body } } : undefined),
    };
  };
  // Clicks an update choice; throws unless the early versions switch follows at once, before the save answers.
  const pickPolicy = async (ui, value, disabled) => {
    const got = await ui.page.evaluate(
      (v, sel) => {
        document.querySelector(`input[name="update-policy"][value="${v}"]`).click();
        return document.querySelector(sel).disabled;
      },
      value,
      BETA
    );
    if (got !== disabled) throw new Error(`with "${value}" chosen the switch has disabled=${got}`);
  };
  // "Don't update by itself": the switch is off limits but still shows it was on; another choice
  // enables it again.
  const betaDisabled = (name, dark) => ({
    name,
    dark,
    inApp,
    api: (f) => configApi(f, { beta_updates: true, update_policy: "off" }, (body) => Object.keys(body).join() === "update_policy"),
    go: async (ui) => {
      await ui.click("#settings-btn");
      await ui.see(`${BETA}:checked:disabled`);
      await pickPolicy(ui, "all", false);
      await textIs(ui, "#settings-saved", S.settings_saved);
      await ui.see(`${BETA}:checked:not(:disabled)`);
      await pickPolicy(ui, "off", true);
      await ui.see(`${BETA}:checked:disabled`);
    },
  });
  // The tray's state rule: problem, then backing up, then overdue, then idle; and which
  // problems open the window. Each case is a status and what the tray must make of it; the
  // picture is home with all three at once.
  const trayStates = () => {
    let cases;
    return {
      name: "tray-states",
      inApp,
      api: (f) => {
        const full = f.run("Failed", f.t("drive_full"), 600, "Completed", "b1", "drive_full");
        const backingUp = f.run("Partial", f.progress(42, 1312, 3120).message, null, "BackingUp", "b2");
        const unplugged = f.run("Failed", f.t("unplugged_during_backup"), 600, "Completed", "b1", "unplugged");
        const wrong = f.run("Failed", f.t("wrong_passphrase"), 600, "Completed", "b2", "wrong_passphrase");
        const b1 = f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY });
        const b2 = f.backup("b2", "Work documents", { connected: true, last: NOW - DAY });
        const b3 = f.backup("b3", "Old laptop", { last: NOW - 10 * DAY });
        const held = { ...b1, options: { ...b1.options, cleanup_hold: true } };
        const running = { b2: f.progress(42, 1312, 3120) };
        const all = f.status({ backups: [b1, b2, b3], running, lastRuns: { b1: full, b2: backingUp } });
        cases = [
          [all, "problem", "Family laptop needs you", ["b1:drive_full"]],
          [f.status({ backups: [b1, b2, b3], running, lastRuns: { b2: backingUp } }), "running", "Backing up Work documents… 42%", []],
          [f.status({ backups: [b1, b2, b3] }), "overdue", "Old laptop: last backup 10 days ago", []],
          [f.status({ backups: [b1, b2] }), "idle", S.last_backup_when.replace("{{when}}", S.yesterday), []],
          [f.status({ backups: [b1, b2, b3], lastRuns: { b1: full, b2: wrong } }), "problem", "2 backups need you", ["b1:drive_full", "b2:wrong_passphrase"]],
          [f.status({ backups: [held, b2] }), "problem", "Family laptop needs you", ["b1:cleanup_hold"]],
          // Unplugged shows as a problem but doesn't open the window.
          [f.status({ backups: [b1, b2], lastRuns: { b1: unplugged } }), "problem", "Family laptop needs you", []],
        ];
        return { "GET /status": all, "GET /devices": f.usb() };
      },
      go: async (ui) => {
        await ui.see('.backup-card.problem[data-drive-id="b1"]');
        const got = await ui.page.evaluate((list) => list.map(([status]) => trayStatus(status)), cases);
        cases.forEach(([, state, text, attention], i) => {
          const want = JSON.stringify({ state, text, attention });
          if (JSON.stringify(got[i]) !== want) throw new Error(`tray case ${i}: ${JSON.stringify(got[i])}, not ${want}`);
        });
      },
    };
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
      api: (f) => ({
        "GET /status": holdStatus(f, { lastRun: f.run("Failed", f.t("kept_old_versions_drive_full"), 600, "Completed", "b1", "held_drive_full") }),
      }),
      go: async (ui) => {
        await textIs(ui, ".backup-card.problem .card-sentence", S.kept_old_versions_drive_full);
        await textIs(ui, PROBLEM_FIX, S.free_up_space);
        await ui.see(HOLD);
      },
    },
    // One state per problem: the card says what happened and offers the fix.
    problemState("problem-read-only", "drive_read_only", "drive_read_only", S.how_to_fix, async (ui) => {
      await ui.click(PROBLEM_FIX);
      const help = [S.drive_read_only_help_windows, S.drive_read_only_help_mac, S.drive_read_only_help_linux];
      await ui.page.waitForFunction((want) => want.includes(document.getElementById("modal-body").textContent), { timeout: 5000 }, help);
    }),
    problemState("problem-wrong-passphrase", "wrong_passphrase", "wrong_passphrase", S.try_again, async (ui) => {
      // The second button asks for the recovery passphrase.
      await ui.click(`${PROBLEM_FIX} + .btn.secondary`);
      await ui.see("#modal-passphrase");
      await textIs(ui, "#modal-body", S.enter_recovery_passphrase_for.replace("{{name}}", "Family laptop"));
    }),
    problemState("problem-drive-full", "drive_full", "drive_full", S.choose_what_to_keep, async (ui) => {
      await ui.click(PROBLEM_FIX);
      await ui.see('#options-overlay [data-pane="cleanup"]');
    }),
    problemState("problem-unplugged", "unplugged", "unplugged_during_backup", S.back_up_now),
    problemState("problem-folders-not-found", "folders_not_found", "no_folders_found", S.choose_folders, async (ui) => {
      await ui.click(PROBLEM_FIX);
      await ui.see("#edit-folders-overlay #edit-folders-docs");
    }),
    problemState(
      "problem-engine-missing",
      "engine_missing",
      "backup_engine_missing_please_r",
      S.reinstall_aegis,
      async (ui) => {
        // Fails unless the page asks the agent to open the download page.
        await ui.page.evaluate(() => {
          const real = window.fetch;
          window.fetch = (url, opts) => {
            if (String(url).endsWith("/download-page")) window.downloadPageAsked = true;
            return real(url, opts);
          };
        });
        await ui.click(PROBLEM_FIX);
        await ui.page.waitForFunction(() => window.downloadPageAsked, { timeout: 5000 });
      },
      { "POST /download-page": {} }
    ),
    {
      // The last restore check failed: Check again runs it again.
      name: "problem-check-failed",
      api: (f) => ({
        "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 3600, test: { epoch: NOW - 3000, ok: false } })] }),
        "GET /devices": f.usb(),
      }),
      go: (ui) => textIs(ui, PROBLEM_FIX, S.check_again),
    },
    // A code this version doesn't know: Try again.
    problemState("problem-unknown", "something_new", "backup_did_not_finish", S.try_again),
    // Its Report this problem link opens the report.
    problemState("problem-report", "something_new", "backup_did_not_finish", S.try_again, async (ui) => {
      await serveReport(ui);
      await ui.click(REPORT_LINK);
      await reportShown(ui);
      await textIs(ui, "#report-title", S.report_a_problem);
    }),
    {
      // Settings > Report a problem… in the app: Save full log… offered; Report on GitHub sends
      // the text as edited.
      name: "report-dialog",
      inApp,
      api: (f) => ({ ...homeApi(f), "POST /report/open": reportOpen("github") }),
      go: async (ui) => {
        await openReportFromSettings(ui);
        await textIs(ui, "#report-lead", S.report_lead);
        await ui.see("#report-save:not(.hidden)");
        await ui.click("#report-github");
        await textIs(ui, "#report-status", S.report_github_hint);
      },
    },
    {
      // The same in Serbian; Email instead says where to write if no email opened.
      name: "report-dialog-sr",
      lang: "sr",
      inApp,
      api: (f) => ({ ...homeApi(f), "POST /report/open": reportOpen("email") }),
      go: async (ui) => {
        await openReportFromSettings(ui);
        await ui.click("#report-email");
        await textIs(ui, "#report-status", i18n("sr").strings.report_email_hint.replace("{{address}}", "support.aegis@kostavukicevic.com"));
      },
    },
    {
      // The user's own text is too long for a link: the hint to save the log and attach it.
      name: "report-too-long",
      inApp,
      api: homeApi,
      go: async (ui) => {
        await refuse(ui, "/report/open", 400, S.report_too_long_for_link);
        await openReportFromSettings(ui);
        await ui.click("#report-github");
        await textIs(ui, "#report-status.failed", S.report_too_long_for_link);
      },
    },
    {
      // Two backups on one drive: the first one's problem stays on its card while the second
      // one's later backup went fine.
      name: "problem-two-backups-one-failing",
      api: (f) => {
        const failed = f.run("Failed", f.t("drive_full"), 7200, "Completed", "b1", "drive_full");
        const fine = f.run("Success", f.t("everything_saved"), 600, "Completed", "b2");
        return {
          "GET /status": f.status({ backups: twoBackups(f), lastRun: fine, lastRuns: { b1: failed, b2: fine } }),
          "GET /devices": f.usb(),
        };
      },
      go: async (ui) => {
        await textIs(ui, `.backup-card.problem[data-drive-id="b1"] .card-sentence`, S.drive_full);
        await announced(ui, `Family laptop: ${S.drive_full}`);
        await ui.see('.backup-card.ready[data-drive-id="b2"] .badge.ok');
      },
    },
    {
      // Two backups fail in the same screen update: both problems are read out, one line each,
      // in the order of their cards.
      name: "problem-two-at-once",
      api: (f) => {
        const full = f.run("Failed", f.t("drive_full"), 600, "Completed", "b1", "drive_full");
        const wrong = f.run("Failed", f.t("wrong_passphrase"), 600, "Completed", "b2", "wrong_passphrase");
        return {
          // Both last good backups are older than the failed runs, or a card isn't a problem.
          "GET /status": f.status({
            backups: [
              f.backup("b1", "Family laptop", { connected: true, last: NOW - 2 * DAY }),
              f.backup("b2", "Work documents", { connected: true, last: NOW - DAY }),
            ],
            lastRuns: { b1: full, b2: wrong },
          }),
          "GET /devices": f.usb(),
        };
      },
      go: async (ui) => {
        await textIs(ui, `.backup-card.problem[data-drive-id="b1"] .card-sentence`, S.drive_full);
        await textIs(ui, `.backup-card.problem[data-drive-id="b2"] .card-sentence`, S.wrong_passphrase);
        const cards = await ui.page.$$eval(".backup-card.problem", (els) => els.map((e) => e.dataset.driveId));
        if (cards.join() !== "b1,b2") throw new Error(`problem cards in order ${cards.join()}, not b1,b2`);
        const want = [`Family laptop: ${S.drive_full}`, `Work documents: ${S.wrong_passphrase}`];
        await ui.page
          .waitForFunction(
            (lines) => {
              const region = document.getElementById("problem-announce");
              const ps = [...(region?.children || [])];
              return (
                ps.length === lines.length &&
                ps.every((p, i) => p.tagName === "P" && p.textContent === lines[i]) &&
                region.textContent === lines.join("")
              );
            },
            { timeout: 5000 },
            want,
          )
          .catch(() => {
            throw new Error(`the two problems weren't read out as one line each: ${want.join(" | ")}`);
          });
      },
    },
    {
      // Backing up, with a quiet Stop button. Stop names the backup; the card goes back to how it
      // was before, with a short Stopped note and no problem.
      name: "backup-stopped",
      api: (f) => {
        const b = [f.backup("b1", "Family laptop", { connected: true, last: NOW - DAY })];
        const running = f.run("Partial", f.progress(42, 1312, 3120).message, null, "BackingUp");
        return {
          "GET /status": f.status({ backups: b, running: { b1: f.progress(42, 1312, 3120) }, lastRun: running }),
          "GET /devices": f.usb(),
          "POST /backup/cancel": (body, api) => {
            if (JSON.stringify(body) !== JSON.stringify({ drive_id: "b1" })) return undefined;
            api["GET /status"] = f.status({ backups: b, lastRuns: {}, stopped: ["b1"] });
            return {};
          },
        };
      },
      go: async (ui) => {
        await ui.click(".backup-card.running .card-actions .btn.ghost");
        await textIs(ui, '.backup-card.ready[data-drive-id="b1"] .card-sentence', S.backup_stopped);
        await notThere(ui, ".backup-card.problem");
      },
    },
    { name: "home-backing-up-stop", api: runningApi, go: (ui) => textIs(ui, ".backup-card.running .card-actions .btn.ghost", S.stop) },
    {
      // Plugged in, last backup 10 days ago with a 7-day reminder: no longer Up to date.
      name: "home-up-to-date-expired",
      api: (f) => ({ "GET /status": f.status({ backups: [f.backup("b1", "Family laptop", { connected: true, last: NOW - 10 * DAY })] }), "GET /devices": f.usb() }),
      go: async (ui) => {
        await ui.see(".backup-card.ready .badge.warn");
        await notThere(ui, ".backup-card .badge.ok");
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
    trayStates(),
    {
      // Support Aegis in the footer asks the agent to open the support page, with nothing in it.
      name: "settings",
      inApp,
      api: (f) => ({ ...homeApi(f), "POST /support-page": (body) => (JSON.stringify(body) === "{}" ? {} : undefined) }),
      go: async (ui) => {
        await openSettings(ui);
        await textIs(ui, "#support-aegis", S.support_aegis);
        await ui.page.evaluate(() => {
          const real = window.fetch;
          window.fetch = (url, opts) => {
            if (String(url).endsWith("/support-page")) window.supportPageAsked = true;
            return real(url, opts);
          };
        });
        await ui.click("#support-aegis");
        await ui.page.waitForFunction(() => window.supportPageAsked, { timeout: 5000 });
        // The picture shows the link at rest, not hovered or focused.
        await ui.page.mouse.move(0, 0);
        await ui.page.evaluate(() => document.activeElement.blur());
      },
    },
    {
      name: "settings-sr",
      lang: "sr",
      inApp,
      api: homeApi,
      go: async (ui) => {
        await ui.click("#settings-btn");
        await textIs(ui, "#about-stay-safe", i18n("sr").strings.about_backups_stay_safe);
        await textIs(ui, "#support-aegis", i18n("sr").strings.support_aegis);
        await textIs(ui, 'label[for="beta-updates"] .settings-note', i18n("sr").strings.updates_early_note);
      },
    },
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
      // Try new versions early, turned on: "✓ Saved" once the agent took exactly that.
      name: "settings-beta-on",
      inApp,
      api: (f) => configApi(f, {}, (body) => JSON.stringify(body) === JSON.stringify({ beta_updates: true })),
      go: async (ui) => {
        await openSettings(ui);
        await ui.click(BETA);
        await textIs(ui, "#settings-saved", S.settings_saved);
        await ui.see(`${BETA}:checked`);
      },
    },
    {
      // Saved as on: the switch is on when Settings opens.
      name: "settings-beta-on-dark",
      dark: true,
      inApp,
      api: (f) => configApi(f, { beta_updates: true }),
      go: async (ui) => {
        await ui.click("#settings-btn");
        await ui.see(`${BETA}:checked:not(:disabled)`);
      },
    },
    betaDisabled("settings-beta-disabled", false),
    betaDisabled("settings-beta-disabled-dark", true),
    {
      // Saving fails: a refused "Don't update by itself" leaves the switch usable, and the
      // refused switch goes back to off behind the message.
      name: "settings-beta-not-saved",
      inApp,
      api: homeApi,
      go: async (ui) => {
        await openSettings(ui);
        await refuse(ui, "/config", 500, S.couldn_t_save_settings_check_f);
        await pickPolicy(ui, "off", true);
        await textIs(ui, "#modal-body", S.couldn_t_save_settings_check_f);
        await ui.see(`${BETA}:not(:disabled)`);
        await ui.click("#modal-confirm");
        await ui.page.waitForSelector("#modal-overlay", { hidden: true, timeout: 5000 });
        await ui.click(BETA);
        await textIs(ui, "#modal-body", S.couldn_t_save_settings_check_f);
        await ui.see(`${BETA}:not(:checked)`);
        await hidden(ui, "#settings-saved:not(:empty)");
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
        await refuse(ui, "/drives/change-passphrase", 400, "wrong_passphrase");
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
