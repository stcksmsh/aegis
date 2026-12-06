# State 2026-12-06

## Goal
Aegis 1.1.0: UI/flow redesign + trust features + bug reporting + Microsoft Store build. Plan: docs/PLAN-1.1.md (slices S1-S15). Mockups (owner-approved): .claude/tmp/mockups/*.dc.html in the main checkout (from aegis-mockups.zip).

## Done
- v1.0.0 released (5a0c6c0). v1.0.1 released 2026-12-06 (tag on 0b9b0c0) = plan S0.

## In flight
- plan-1.1 docs PR (this file + docs/PLAN-1.1.md), branch claude/plan-1.1.

## Next
1. Group A: S1 gallery in CI (needs ci.yml gate approval), S2 tokens + light default. Parallel.
2. Group B (S3 home, S4 setup, S5 passphrase) serial: same frontend files.
3. Then C, D, E, S15 per plan.
4. Carried over: Windows offers internal second disks for setup; minors (kit README languages in kit.rs + i18n.rs; 2-partition Windows stick 2nd letter waits 3 s); owner times plug-in on real Mac/Windows.

## Waiting on owner
- See coordinator's last message (gate approval for S1, local-build rule).
- Later: S12 support email, S13 Sponsors, S14 Partner Center identity values.

## Decisions
- Owner 2026-12-06: 1.1 plan approved, all mockups "all ok". Name stays Aegis; no hardcoded product name in new code.
- Owner 2026-12-06: 1.0.1 waited for both speedups and Swedish; empty languages stay empty.
- Owner 2026-12-06: macOS/Windows detection = OS drive-arrival events.
- Coordinator 2026-12-06: a language is offered when >=95% of English texts are filled.
- Owner 2026-11-21: prune when <10% free, keep 3 newest; shrink threshold >30% and >=50 files, warn only.

## Hard-won facts
- Owner 2026-12-06: NO local builds until lifted. Builders and reviewers rely on CI only; say so in every brief.
- Weblate PRs: merge with `gh pr merge --merge`, never squash.
- Release: release.yml checks tauri.conf version == tag; [security] from tag message. Feeds are assets on track-* releases.
- Demo/screens: scripts/demo/make-demo.sh installs puppeteer-core@23 into $DEMO_DIR/node; record.js drives file:// frontend with /usr/bin/google-chrome.
- Frontend theming today: :root dark default, :root[data-theme="light"] set by app.js; font Fira Sans stack.
- Worktrees of squash-merged PRs #7, #8, #10, #11 stay (hook refuses removal). Harmless.
- `gh pr edit` broken: use gh api. Each push cancels the previous CI run: watch run ids.
- Merge per PR only on owner's "merge <n>".
