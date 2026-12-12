# State 2026-12-12 (#51-#74 merged; beta.2 untagged)

## Goal
Aegis 1.1.0: UI/flow redesign + trust features + bug reporting + Microsoft Store build. Plan: docs/PLAN-1.1.md (slices S1-S15). Mockups (owner-approved): .claude/tmp/mockups/*.dc.html in the main checkout (from aegis-mockups.zip).

## Done
- v1.0.0 released (5a0c6c0). v1.0.1 released 2026-12-06 (tag on 0b9b0c0) = plan S0.
- Plan docs: PR #12 (413bada). S2 tokens-light: PR #13 (9ddfcc6). S1 ui-gallery: PR #14 (fedaac2). internal-disks: PR #15 (bb5a9a4), owner Windows check of `internal` still open. lastrun-id: PR #17 (5eb26a9). S3 home-cards: PR #16 (e3eec5b). demo-home: PR #18 (e52abcd). S4a setup-drive-first: PR #19 (9ad7913). demo-setup: PR #20 (4efa91d). S4b drive-found: PR #21 (213e88c). setup-sizes: PR #22 (3cd78c8). S5a passphrase-step: PR #23 (b7dea2e). Weblate conflict fix: PR #25 (091fb02). S5b save-pdf: PR #24 (087d741). Pause state: PR #26 (e367928). S6 test-restore: PR #27 (bc7cf71). Weblate et: PR #29 (8d6be59). S7 restore redesign: PR #31 (1fceba2). Win unzip fix: PR #33. S7b restore polish: PR #32 (8a34c64). S8a per-backup options + app-wide Settings: PR #35 (b60a7ea). S8b card ⋯ menu dialogs, Advanced removed: PR #36 (f5ee1f9). S9a recovery + change passphrase agent routes: PR #38 (f2f48b4). S9b recovery + change passphrase screens: PR #40 (d798fd9). S10 cleanup hold after a mass change: PR #42 (c4aca2c). S9c nicer sheet (logo, QR, English lines): PR #43 (914067c). S11a plain errors, per-backup last result, Stop: PR #45 (b4a3caa). S11b tray states, window only when needed, removal text: PR #46 (e73297d). S12 report a problem: PR #47 (808a02a). S13 "Made with Aegis" kit line, Support Aegis link, FUNDING.yml: PR #48 (8c7977b). 1.1.0-beta.1: PR #49 (97f64dc), tag v1.1.0-beta.1 released (prerelease). S14 Microsoft Store MSIX (store feature, StartupTask, ci.yml Store package job, release.yml msix job; owner-approved gate change): PR #50 (16e3434). 1.1.0-beta.2 bump: PR #51 (d0e2b35), not tagged. Dec 11 cloud run: continue-last-backup #52 (3d3ef48), nonslop cloud profile #54 (469f18e), minor tests S8a/S9a/S11a #55 (2fbd792), Serbian README BOM #56 (744a6ec), RunResult unknown fields kept #57 (31719c0), guide+CHANGELOG match 1.1 #58 (d08693f), undo stopped keeps latest run #59 (a29d475), stale saved passphrase forgotten on any run #60 (9fdfb91), blank sheet English hand line #61 (20ae33e), every problem announced #62 (99f8efd), Store lines held until listing live #63 (b636b2b). Continued backup edges (same snapshot for time+folders; only drive-letter folder paths, no \\?\ or network shares from the drive) #64 (bb69694). Gallery state problem-two-at-once + ipc.md continued-backup rules #65 (d88744e). State #53 (abca499). i18n test no longer assumes Spanish unoffered #67 (7bbc2be). Same computer under Foo / Foo.local (case-insensitive; forget passes --host per own spelling, --group-by= empty) #68 (fb4b4eb). Change/recovery passphrase errors answered as codes (wrong_passphrase, passphrase_too_short, enter_your_passphrase, couldn_t_read_the_saved_passph) #69 (43ae4cd). Passphrase sheet export gets its own window label each time (fixes "Couldn't save" on a quick second save) #70 (f4e4e35). ipc split 1 (restore routes -> ipc/restore.rs) #71 (73830d4). Weblate es/et/fr incl. erase word ELIMINAR/SUPPRIMER #30 (62e2d72). macOS CI reruns tests one at a time after a failure (owner-approved ci.yml change) #72 (6858c76). ipc split 2 (setup_drive -> ipc/setup.rs) #73 (66fd04a). ipc split 3 (drive routes -> ipc/drives.rs; ignored FormatRequest.label field dropped instead of allow(dead_code)) #74 (63d6383).

## In flight
- 1.1.0-beta.2 prerelease (version bumped in #51; not tagged; tag needs owner's yes): adds the Store package. Windows MSI needs a numeric version: tauri.conf.json bundle.windows.wix.version = "1.1.0.2"; remove it for v1.1.0. MSIX version is X.Y.Z.0, so only one of beta/final of a version can go to the Store: upload 1.1.0 final.

## Next
1. Release gate (owner 2026-12-10): beta.1 -> owner installs on this Linux laptop (aegis .deb 1.0.0 installed, not running) and re-adds the USB stick -> owner tests real Windows + Mac -> a non-technical person tries it unaided -> blocking fixes in beta.2 -> owner look-over and "go" -> coordinator bumps version, writes CHANGELOG, tags v1.1.0. S14 (MSIX) runs in parallel. 1.0 users on the "security" policy don't auto-update to 1.1 (by design).
2. S14 MS Store MSIX (identity below), S15 release 1.1.0. After: distribution slices (winget, Chocolatey, Scoop, SignPath free OSS signing, Flathub, Snap, AUR, landing page w/ demo GIF), then adoption: quiet launch w/ 5-10 non-tech testers, then Show HN/reddit/It's FOSS/OMG Ubuntu/AlternativeTo/sr-sv-et communities.
3. Open minors:
   - #52: configs with epoch set but snapshot id None get one extra restore check (harmless); setup_drive wiring of newest_snapshot_epoch tested via helper only.
   - S9b: a recovery passphrase made on another computer typed as 'current' in Change is removed (documented, UI warns).
   - S10 hold wiring in run_backup covered only by e2e; hold/count saved only at run end; removing a folder on purpose still triggers the hold (by choice).
   - S11b window not raised when visible but buried/unfocused; a persisting problem opens the window on every launch (in-memory seen set); unplugged = red tray without opening the window. NSIS uninstall text skipped (outside scope).
   - S12 scrub roots come from the current config only (a removed folder's paths in old logs get only <home> replaced); a short username/computer name is replaced whole-word everywhere; a backed-up folder's own name stays in reports (by design).
   - S14 Store build: if the user turns the startup task off in Windows settings, Aegis retries enabling it each launch (main.rs ~345, harmless). Store and regular installs both use port 7878: don't install both. Not tested in CI: StartupTask, USB arrival, Credential Manager, tray, logs under the package LocalCache (docs/STORE.md). Package config lives in %LOCALAPPDATA%\Packages\stcksmsh.AegisBackup_7heyjfhdwbq50\LocalCache\Roaming\aegis.
   - Gallery can't show a non-English blank passphrase sheet: the sheet is rendered by the agent (sheet.rs) and the gallery mocks it; #61's Rust test covers the English line. Needs a new capture path if wanted.
   - #68: previous_computers match closure hard to read; a new own-name spelling appearing between snapshot list and forget is pruned next run.
   - #67: test uses fr as the unoffered real file: first French translation will break it again.
   - #30: et erase_word KUSTUTA but et prompt asks ERASE (both accepted); es/et/fr carry ~130 keys not in en.json (pre-existing, unused).
   - Carried over: kit README languages in kit.rs + i18n.rs; 2-partition Windows stick 2nd letter waits 3 s.

## Waiting on owner
- Tag v1.1.0-beta.2 (needs his yes; tags/releases/Store/public always do).
- Beta tests: install beta.1 here, re-add the USB stick (S11a builder tests reset ~/.config/aegis/config.json on 2026-12-10; guard now merged), then real Windows + Mac: Save as PDF / Print, plug-in timing, tray icon, Report a problem.
- Find a non-technical tester.
- Optional: Gmail signature with the logo for support.aegis@; PublisherDisplayName change (tell the coordinator).

## Decisions
- Owner 2026-12-12: yes to Weblate erase_word fixes (es ELIMINAR, fr SUPPRIMER, if good translations) and to a ci.yml gate change: macOS lib tests rerun with --test-threads=1 after a crash, to name the crashing test.
- Owner 2026-12-12: merge Weblate #30 (Spanish offered from 95%); split ipc.rs next (pure refactor, small PRs).
- Owner 2026-12-11: ask him before any edit on Weblate (public translation data). The es language_name "Inglés" -> "Español" fix stands.
- Owner 2026-12-11: one coordinator chat instance per project, local only (no cloud instances). Subagents (builders, reviewers) as needed up to max_in_flight; mind laptop RAM/disk: one heavy cargo build at a time.
- Owner 2026-12-11: coordinator merges its own PRs, gate files included, once review clean/minor at head + CI green ("Yes, merge all"). Tags, releases, Store, repo description/topics, anything public need his yes. Store line stays out of guide/CHANGELOG/STORE.md until the listing is live. Cloud runs are lean: one small PR at a time, one reviewer, no exploration.
- Owner 2026-12-10: Microsoft Store identity (S14): name "Aegis Backup" ("Aegis" taken), Package/Identity/Name stcksmsh.AegisBackup, Publisher CN=055D339A-E7FC-4D9E-A433-6DE91082B0F0, PublisherDisplayName stcksmsh, PFN stcksmsh.AegisBackup_7heyjfhdwbq50, Store ID 9P7TS7GHV94X.
- Owner 2026-12-10: support.aegis@kostavukicevic.com live (Cloudflare Email Routing -> Gmail, Send mail as via smtp.gmail.com; SPF includes _spf.google.com; DMARC p=none). GitHub Discussions on (Report a problem's "Ask a question").
- Owner 2026-12-10: passphrase sheet QR points to https://kostavukicevic.com/aegis/; sheet in the app language with small grey English lines under it (English only when the app is English).
- Owner 2026-12-10: max distribution coverage + adoption plan. No Apple Developer ($99/yr) until Aegis + Kabl V1/V2 are polished and users justify it: Mac stays unsigned ("Open Anyway"), no Homebrew cask, no Mac App Store. Linux apt/PPA skipped (Flathub covers it).
- Owner 2026-12-10: no analytics/telemetry; usage = release download counts + update-feed (track-*) asset download counts. Coordinator: S8a keeps downgrade promise via frozen write-only legacy global fields.
- Owner 2026-12-10: S8 = A: options are per backup (TrustedDrive), config v1->v2 migration copies old global values into each backup. App-wide Settings: language, autostart, look, updates, about. Split S8a (agent + Settings) / S8b (⋯ menu screens).
- Owner 2026-12-10: approved gate change to scripts/fetch-restic.sh (PR #33): fall back to Windows System32 tar.exe when a runner lacks unzip (Windows E2E failed on PR #32).
- Owner 2026-12-10: resume 1.1 now (S7 on); email setup later.
- Owner 2026-12-10: support email for S12 = support.aegis@kostavukicevic.com (shared domain, so aegis-specific). DNS for kostavukicevic.com is on Cloudflare.
- Owner 2026-12-08: resume 1.1; don't hog disk/CPU/RAM. Applied: one builder at a time; builders share CARGO_TARGET_DIR=<main>/target, CARGO_BUILD_JOBS=6, nice; no local e2e/cross builds (CI does them); `cargo clean` worktree targets after merge.
- Coordinator 2026-12-08 (premium rule): S6 result persists per backup in the computer's config (additive optional field), so the card keeps 'Your backup works' after restart.
- Owner 2026-12-07: S5b = B: "Save as PDF" opens a native save dialog and writes a real PDF via each OS webview's own PDF export (src-tauri, no new crate; same-version direct deps of crates tauri already pulls are ok). Also make Print work on macOS if window.print() is dead in WKWebView.
- Coordinator 2026-12-07: S5 split: S5a suggested passphrase + save step (sheet now carries the passphrase when given at setup, blank line otherwise), words via Rust OsRng + EFF list; S5b Save as PDF separately.
- Coordinator 2026-12-07 (premium rule): restore-only opens never keychain the passphrase; entry dropped on unplug/restart; drive-found screen not shown for drives this computer already backs up to; Continue never silently changes an existing backup's folders.
- Owner 2026-12-07: "most polished and premium, that's what we do" = standing rule: pick the most polished option. Applied: drive-found Get files back = restore-only opening (no auto backups, no card); setup sizes = add agent data (free space, folder size/count, fit bar) after S4b.
- Coordinator 2026-12-06: S4a ships without drive free space, folder sizes, fit bar (agent lacks data); Edit folders dialog's typed path stays until S8.
- Owner 2026-12-06: "merge yourself, continue working": coordinator merges each PR once verify ok, review clean/minor at head, CI all green, branch has master. Then keeps going through the plan.
- Owner 2026-12-06: Windows keeps internal second disks in the setup list, marked as internal (agent flag `internal` + "Internal disk" badge in S4).
- Owner 2026-12-06: S1 may change .github/workflows/ci.yml (gallery job; coordinator applies via GitHub API). Local builds allowed again (lifts the earlier ban).
- Owner 2026-12-06: 1.1 plan approved, all mockups "all ok". Name stays Aegis; no hardcoded product name in new code.
- Coordinator 2026-12-06: a language is offered when >=95% of English texts are filled.
- Owner 2026-11-21: prune when <10% free, keep 3 newest; shrink threshold >30% and >=50 files, warn only.

## Hard-won facts
- macOS lib tests: SIGSEGV on a2c653e (run 48830111630) and SIGABRT at 9209758c killed the whole test binary, test unnamed. Since #72, CI reruns macOS tests with --test-threads=1 after a failure: the rerun log names the crashing test.
- S7 (2026-12-10): POST /v1/restore takes new_folder (agent makes "Restored <date>" on Desktop, (2).. never reuses; empty folder after Ok -> 422 nothing_was_restored); /v1/snapshots/stats takes paths. Restore UI in frontend/restore.js. Other locales lack S7 keys (Weblate). `nonslop slice verify` can leave the main checkout detached: `git switch master` after.
- S6 open minors: gallery state setup-test-restore-problem captures the busy row after Try again, not the problem row itself; scripts/gallery/README.md lacks the 5 new states (out of scope).
- Coordinator briefs, verify and CI logs live in .claude/tmp/coord/
- Swedish sits at the 95% offer line after S4a: any new en key needs sv text or Swedish stops being offered.
- POST /drives/setup writes remember/ask into config but does not delete saved passphrases; only POST /config does (ipc.rs; setup route in ipc/setup.rs).
- i18n test serbian_matches_english (apps/agent/src/i18n.rs) needs sr.json keys == en.json keys, and flatten() drops "" values: new en keys need real Serbian text in sr.json (empty fails). Any slice changing en keys must include locales/sr.json in scope.
- Weblate PRs: merge with `gh pr merge --merge`, never squash. Weblate conflict 2026-12-07: our slices edit sv.json/sr.json directly, so Weblate's rebase can conflict. Fix: fetch https://hosted.weblate.org/git/aegis/app/ master, replay its commits on a branch, PR (#25), then Weblate 'Discard local changes' (NOT 'Reset and reapply': rewrites old DB values). Weblate API token in env WEBLATE_TOKEN (.claude/settings.local.json); Weblate set to rebase, push on commit, 1 h. language_name has a translator explanation (2026-12-07). Weblate translates language_name literally: check it.
- Demo/screens: scripts/demo/make-demo.sh installs puppeteer-core@23 into $DEMO_DIR/node; record.js drives file:// frontend with /usr/bin/google-chrome.
- Frontend theming today: :root dark default, :root[data-theme="light"] set by app.js; font Fira Sans stack.
- Gate change in a slice: put the gate path in Scope In AND "## Gate files", else verify fails scope. Apply it via gh api contents PUT on the branch.
- `gh pr edit` broken: use gh api.
- ipc.rs is split: ipc/restore.rs, ipc/setup.rs, ipc/drives.rs (`use super::*`, pub(super)). slopstop blocks a moved #[allow(...)] as 'suppression-added'. A builder can end with no report: check `nonslop status` and verify yourself.
- Merge: the auto-mode classifier can block `gh pr merge` unless the owner's word is in the session; his 2026-12-11 rule (Decisions) is that word, relayed in the brief. If blocked, report Blocked.
- Builders delete target/gallery on finish: take captures from the CI "ui-gallery" artifact (`gh run download <run> -D ...`).
- Project lint skips test code: clippy on tests only shows in `nonslop slice verify`. config.rs:300 items_after_test_module pre-exists (all-targets).
