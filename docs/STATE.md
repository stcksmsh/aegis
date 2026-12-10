# State 2026-12-10 (S10 + S9c merged; S11a in flight)

## Goal
Aegis 1.1.0: UI/flow redesign + trust features + bug reporting + Microsoft Store build. Plan: docs/PLAN-1.1.md (slices S1-S15). Mockups (owner-approved): .claude/tmp/mockups/*.dc.html in the main checkout (from aegis-mockups.zip).

## Done
- v1.0.0 released (5a0c6c0). v1.0.1 released 2026-12-06 (tag on 0b9b0c0) = plan S0.
- Plan docs: PR #12 (413bada). S2 tokens-light: PR #13 (9ddfcc6). S1 ui-gallery: PR #14 (fedaac2). internal-disks: PR #15 (bb5a9a4), owner Windows check of `internal` still open. lastrun-id: PR #17 (5eb26a9). S3 home-cards: PR #16 (e3eec5b). demo-home: PR #18 (e52abcd). S4a setup-drive-first: PR #19 (9ad7913). demo-setup: PR #20 (4efa91d). S4b drive-found: PR #21 (213e88c). setup-sizes: PR #22 (3cd78c8). S5a passphrase-step: PR #23 (b7dea2e). Weblate conflict fix: PR #25 (091fb02). S5b save-pdf: PR #24 (087d741). Pause state: PR #26 (e367928). S6 test-restore: PR #27 (bc7cf71). Weblate et: PR #29 (8d6be59). S7 restore redesign: PR #31 (1fceba2). Win unzip fix: PR #33. S7b restore polish: PR #32 (8a34c64). S8a per-backup options + app-wide Settings: PR #35 (b60a7ea). S8b card ⋯ menu dialogs, Advanced removed: PR #36 (f5ee1f9). S9a recovery + change passphrase agent routes: PR #38 (f2f48b4). S9b recovery + change passphrase screens: PR #40 (d798fd9). S10 cleanup hold after a mass change: PR #42 (c4aca2c). S9c nicer sheet (logo, QR, English lines): PR #43 (914067c).

## In flight
- S11a plain errors (one sentence + one fix button per problem, error codes, per-backup last result, Stop backup route): claude/slice-plain-errors, builder. Brief .claude/tmp/coord/brief-s11a.md.

## Next
1. S11a (in flight), then S11b (tray states, start minimized at login, uninstall/About text). Open minors: S9b change errors are matched by translated text (degrades if agent and UI languages differ); S8a setup keychain delete (ipc.rs ~1122) has no direct test; S9a recovery_key_id in-memory rollback on config.save failure (keys.rs ~221) has no unit test; a recovery passphrase made on another computer typed as 'current' in Change is removed (documented, UI warns); S10 hold wiring in run_backup covered only by e2e, hold/count saved only at run end, removing a folder on purpose still triggers the hold (by choice); S9c blank non-English sheet has no English line under 'write it by hand', escaping test covers the warning only.
2. Then S12, S13, S14 MS Store, S15 release 1.1.0. After: distribution slices (winget, Chocolatey, Scoop, SignPath free OSS signing, Flathub, Snap, AUR, landing page w/ demo GIF), then adoption: quiet launch w/ 5-10 non-tech testers, then Show HN/reddit/It's FOSS/OMG Ubuntu/AlternativeTo/sr-sv-et communities.
3. Carried over: minors (kit README languages in kit.rs + i18n.rs; 2-partition Windows stick 2nd letter waits 3 s); owner times plug-in on real Mac/Windows.

## Waiting on owner
- Owner setting up support.aegis@kostavukicevic.com: Cloudflare Email Routing -> Gmail, Gmail "Send mail as" via smtp.gmail.com + app password, SPF include:_spf.google.com. Coordinator to check MX/SPF when owner says done.
- Owner to try Save as PDF and Print on a real Mac and Windows machine (only compiled in CI there). Open minor: a save started while the previous hidden window is closing may say "Couldn't save" (sheet_print.rs:210).
- Owner made GitHub Sponsors 2026-12-07 (S13). Later: S14 Partner Center identity values.

## Decisions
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
- S7 (2026-12-10): POST /v1/restore takes new_folder (agent makes "Restored <date>" on Desktop, (2).. never reuses; empty folder after Ok -> 422 nothing_was_restored); /v1/snapshots/stats takes paths. Restore UI in frontend/restore.js. Other locales lack S7 keys (Weblate). `nonslop slice verify` can leave the main checkout detached: `git switch master` after.
- S6 open minors: gallery state setup-test-restore-problem captures the busy row after Try again, not the problem row itself; scripts/gallery/README.md lacks the 5 new states (out of scope). One macOS CI test-binary SIGABRT at 9209758c (other run passed, all later runs green): unexplained flake in pre-existing restic/usb_events tests; if it recurs, run CI tests with RUST_BACKTRACE=1.
- Coordinator briefs, verify and CI logs live in .claude/tmp/coord/
- Swedish sits at the 95% offer line after S4a: any new en key needs sv text or Swedish stops being offered.
- POST /drives/setup writes remember/ask into config but does not delete saved passphrases; only POST /config does (ipc.rs ~674, ~915).
- i18n test serbian_matches_english (apps/agent/src/i18n.rs) needs sr.json keys == en.json keys, and flatten() drops "" values: new en keys need real Serbian text in sr.json (empty fails). Any slice changing en keys must include locales/sr.json in scope.
- S11 open (agent has one global last_run): 'Up to date' badge has no age limit; a failed run's problem state is lost when another backup runs; 'running too long' banner measures whichever run wrote last.
- No API to cancel a running backup (only /restore/cancel). Candidate for S11.
- Weblate PRs: merge with `gh pr merge --merge`, never squash. Weblate conflict 2026-12-07: our slices edit sv.json/sr.json directly, so Weblate's rebase can conflict. Fix: fetch https://hosted.weblate.org/git/aegis/app/ master, replay its commits on a branch, PR (#25), then Weblate 'Discard local changes' (NOT 'Reset and reapply': rewrites old DB values). Weblate API token in env WEBLATE_TOKEN (.claude/settings.local.json); Weblate set to rebase, push on commit, 1 h. language_name has a translator explanation (2026-12-07). Weblate translates language_name literally: check it.
- Demo/screens: scripts/demo/make-demo.sh installs puppeteer-core@23 into $DEMO_DIR/node; record.js drives file:// frontend with /usr/bin/google-chrome.
- Frontend theming today: :root dark default, :root[data-theme="light"] set by app.js; font Fira Sans stack.
- Gate change in a slice: put the gate path in Scope In AND "## Gate files", else verify fails scope. Apply it via gh api contents PUT on the branch.
- `gh pr edit` broken: use gh api.
- Merge: owner delegated merging 2026-12-06, but the auto-mode classifier blocks `gh pr merge` without the owner's word in the session: ask for "merge <n>".
- Builders delete target/gallery on finish: take captures from the CI "ui-gallery" artifact (`gh run download <run> -D ...`).
- Project lint skips test code: clippy on tests only shows in `nonslop slice verify`. config.rs:300 items_after_test_module pre-exists (all-targets).
