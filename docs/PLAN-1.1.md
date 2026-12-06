# Aegis 1.1 — implementation plan

From: planning session with the owner, 2026-12-06. For: the coordinator and the builders working in `stcksmsh/aegis`.
`CLAUDE.md`, `COMPATIBILITY.md`, `SECURITY.md` and `docs/STATE.md` still apply and win over anything here.
Mockup markup (visual reference only, a design-tool format: read it, don't run it) is kept outside the repo by the coordinator and passed to builders by path.

## 0. Context

- Product goal unchanged: a non-technical person installs one file and backs up folders to a USB drive on Windows/macOS/Linux.
- Our edge: **plug in → encrypted backup → anyone can restore from the drive on any OS without the app.** Everything in 1.1 serves trust and first-run success, not breadth.
- 1.1 = UI/flow redesign + trust features + bug reporting + Microsoft Store build. **No new backup targets, no sync, no cloud, no system images.**
- The app keeps the name **Aegis** for now. A rename comes later as its own slice: do not rename anything, and do not hardcode the product name in new code; take it from one constant / the locale files.
- The owner approved mockups of every main screen. Section 3 describes them.

## 1. Order of work

Small PRs, each green in CI and reviewed, in this order. Slices in the same group may run in parallel when their files do not overlap.

| # | Slice | Group |
|---|---|---|
| S0 | Tag v1.0.1 — done 2026-12-06 | owner |
| S1 | UI state gallery in CI | A |
| S2 | Design tokens + light theme default | A |
| S3 | Home screen: per-backup cards, gear, no top nav | B |
| S4 | Unified drive-first setup flow (+ "drive with backups" screen) | B |
| S5 | Passphrase step: suggested passphrase + mandatory save-sheet step | B |
| S6 | First backup + automatic test restore | C |
| S7 | Restore redesign (when / what / where) | C |
| S8 | Settings: autosave, app-wide only; per-backup settings in card menu | C |
| S9 | Recovery passphrase + change passphrase | D |
| S10 | Freeze cleanup after suspicious changes | D |
| S11 | Errors with fix actions, tray states, start minimized | D |
| S12 | "Report a problem" → prefilled GitHub issue / log file / email | E |
| S13 | Referral line on restore kit + passphrase sheet; donations link | E |
| S14 | MSIX build for Microsoft Store (spike first) | E |
| S15 | Docs + changelog + user guide pass, release 1.1.0 | last |

## 2. Global rules for every slice

- `cargo fmt --all`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, e2e green on all three OSes.
- Never weaken: passphrase never on disk/logs/CLI args; drive data is untrusted; API origin/Host checks; **restore never overwrites**.
- **Drive format is a contract** (`COMPATIBILITY.md`). Any change to what is written on a drive needs a format-version bump, a reader for the old version, and a compat test with a fixture drive. Call it out in the PR title.
- All user-facing text goes through `locales/en.json`. No jargon: never "repository", "snapshot", "restic", "IPC", "mount" in UI or user docs. Use "backup", "version", "drive".
- Frontend stays vanilla HTML/JS/CSS, no build step. Prefer deleting code to adding it; the redesign should make `app.js` smaller, not bigger.
- Every slice that changes UI updates the state gallery (S1) in the same PR.
- Accessibility: real `<button>`/`<label>`/`<input>`, keyboard reachable, visible focus, 4.5:1 text contrast, `aria-label` on icon-only buttons, touch targets ≥ 40 px.

## 3. The approved design

### 3.1 Visual language (S2)

Light theme is the default; dark theme follows the system and must exist for every screen (derived from the same tokens). Flat surfaces, no gradient washes, no glassmorphism.

| Token | Light | Use |
|---|---|---|
| `--bg` | `#F6F7F9` | window background |
| `--surface` | `#FFFFFF` | cards, header, footers |
| `--border` | `#E3E7EC` | card borders, dividers (`#D5DBE3` for button borders) |
| `--ink` | `#0E1726` | text |
| `--muted` | `#5B6675` | secondary text (≥ 4.5:1 on white) |
| `--accent` | `#2F69FF` | primary buttons, selection, progress |
| `--accent-soft` | `#EAF0FF` | icon tiles, "backing up" badge bg (text `#1F4FCC`) |
| `--ok` / `--ok-soft` | `#0B6B51` / `#E3FBF4` | up to date, checks |
| `--warn` / `--warn-soft` | `#8A5300` / `#FFF4E0` | overdue, not readable on all OSes |
| `--danger` / `--danger-soft` | `#B42318` / `#FDECEC` | errors, erase |
| brand teal | `#3BE0B6` | logo stroke only |

Type: Inter (body, 13–15 px), Space Grotesk (headings and big status numbers, 18–32 px). Fonts bundled locally (OFL), no network fonts. Radii: cards 14 px, buttons/inputs 10 px, badges pill. Buttons: primary filled accent; secondary white with border; 40–44 px tall. Window baseline 960×640; must also work at 800×600 and stretch gracefully.

### 3.2 Home (S3)

Replaces the top nav (Dashboard / Add backup / Restore / Settings / Advanced) and the global action buttons.

- **Header:** logo + "Aegis" left; right: "Add backup" (secondary) and a gear icon button → Settings.
- **Drive strip** (only when an Aegis-usable drive is plugged in): drive name, free-space bar + "12.4 GB free of 28.7 GB", "Eject" button. Warn styling below 10 % free.
- **"Your backups"**: one card per backup, grid of up to 3 columns. Each card owns its state and buttons:
  - *Backing up*: badge "Backing up", big percentage, progress bar, one plain sentence ("Copying 1,204 of 1,940 changed files. About 4 minutes left."), folder names, "Stop".
  - *Up to date*: badge "Up to date", check + "Today, 14:02", sentence ("Everything was saved. 214 versions kept, back to March."), "Back up now" (primary), "Restore", "⋯".
  - *Waiting for its drive*: badge with age ("9 days ago", warn colour once past the reminder threshold), headline "Plug in WD Passport to back up", sentence with last success date, "Restore" disabled, "⋯".
  - *Problem*: danger badge, one sentence saying what is wrong, one button that fixes it (see S11).
- **"⋯" menu per card:** Folders…, Reminders & schedule…, Cleanup of old versions…, Rename, Change passphrase…, Save recovery passphrase…, Forget on this computer, Delete from drive. Each opens a small focused dialog or panel, not a big settings page.
- Empty state (no backups): one illustration-free panel, "Plug in a USB drive to start" + "Add backup".

### 3.3 Drive with backups found (S4)

Shown when a drive is plugged in that holds Aegis backups this computer does not know. Title "This drive already has N backups", subtitle "They were made on another computer. Nothing on the drive changes until you choose." Three large choices:
1. **Get files back** (primary) → restore flow, asks for that backup's passphrase.
2. **Continue a backup here** → passphrase → adopts the backup (existing handover logic).
3. **Start a new backup** → setup flow with this drive preselected.
Plus "Not now". This screen replaces the passphrase-step hint "already used this drive with a…".

### 3.4 Setup flow (S4, S5, S6)

One flow for first run AND "Add backup" (delete the duplicate `#setup-drive` form). Header "New backup" and a 4-step indicator: Drive · Folders · Passphrase · Done. Footer: Back / Continue.

1. **Drive.** "Which drive should hold your backups?" Radio cards per drive: name, size + free, and a badge: "Works on Windows, Mac and Linux" (exFAT, ok colour) or "Only readable on Windows" / "…on Mac" (NTFS/APFS/HFS+, warn colour), from the existing exFAT preflight. Hint "Don't see your drive? Unplug it and plug it back in." Footer-left link "Erase a drive first…" opens the existing erase confirmation (typing ERASE stays mandatory). Remove the visible "Open drive" button and the restic/udisks preflight lines from the UI (keep the checks; surface only a human message if one fails).
2. **Folders.** Cards for Documents / Pictures / Desktop (checked) with size and file count, plus a dashed "Add a folder" card (native picker only — **remove the free-text path inputs**). Plain folder names, never `~/…` paths. "Name this backup" field prefilled "<user>'s <computer>" style. Live total vs free space bar ("43.4 GB of 52 GB free on SanDisk Ultra"); if it does not fit, say so and suggest unticking the biggest folder.
3. **Passphrase** (S5). Default shows a **suggested passphrase of 4 random words** in large type with "Suggest another" and "Use my own passphrase instead" (then passphrase + confirm fields with the existing strength meter). Words from a bundled wordlist (EFF large wordlist, CC BY 3.0, attribution in docs/licences), chosen with `crypto.getRandomValues` or in Rust with `OsRng`; never logged. Checkbox (on by default): "Remember it on this computer — backups then start by themselves when you plug in the drive."
4. **Done** (S5 + S6). Two panels:
   - *Save your passphrase*: preview of the sheet (passphrase, backup name, drive, date, "To restore on any computer, open the AEGIS-RESTORE folder on the drive"), buttons Print / Save as PDF, checkbox "I have saved my passphrase". **Finish is disabled until that box is ticked** (replaces the one-time "print sheet" offer).
   - *Progress list*: ✓ Drive prepared → First backup with progress and "You can close this window" → Test restore (S6) → ✓ "Your backup works".

### 3.5 Restore (S7)

Opened from a card's "Restore" or from "Get files back". Title "Restore from <backup name>". Three columns:
1. **When:** versions grouped Today / Yesterday / This week / older, latest preselected, "Show older (N more)". Loads automatically when the drive is present (remove the "Show backups" button).
2. **What:** radio Everything / Pick files; search box ("Search in this backup"); folder tree with checkboxes.
3. **Where:** default "a new folder on your Desktop: Restored <date>", button "Choose another folder", note "Aegis never overwrites files that are already on this computer."
Bottom bar: "15 files selected · 48 MB · from today, 14:02" + primary "Restore 15 files" (or "Restore everything"). Progress and stop as today.

### 3.6 Settings (S8)

App-wide only, saved on change (remove both Save buttons; small "✓ Saved" status). Sections:
- *This computer:* Language; Start Aegis when I log in (switch, note "Needed for backups on plug-in"); Look: Light / Dark / System.
- *Updates:* three radios mapped to the existing policy values (`security` default, `all`, `off`). Proposed labels: "Fixes install by themselves (recommended)", "Also install new features", "Don't update by itself" — **check the exact semantics in `updater.rs` and adjust labels to match; do not change the policy logic.**
- *About* footer: "Aegis <version> · free and open source", buttons "Source code" and "Support Aegis" (S13).
- One line: "Folders, reminders and cleanup belong to each backup: open its ⋯ menu."
- The Advanced page goes away: retention numbers → card ⋯ "Cleanup of old versions…"; include filters + skip patterns → ⋯ "Folders…" (collapsed "More options"); deep verify → ⋯ "Check this backup thoroughly"; "Save drive details" → ⋯ menu.

## 4. Slice details and acceptance criteria

### S1 — UI state gallery in CI
Extend `scripts/demo/record.js` (or a sibling script) to render the frontend against a stubbed agent API and screenshot every state into `target/gallery/*.png`, uploaded as a CI artifact (Linux job only). States at minimum: no backups; 1 backup waiting for drive; up to date; backing up; problem; 3 backups mixed; drive-with-backups screen; each setup step; restore with tree; settings; long names; Serbian locale; dark theme; 800×600.
Done when: one CI artifact contains all states and its README lists them.

### S2 — Tokens + light default
CSS custom properties from §3.1 for light and dark; replace hardcoded colours; bundle fonts. Done when: gallery shows both themes, contrast checked.

### S3 — Home
§3.2. Per-card actions call existing API endpoints scoped by backup id. Done when: no top nav, no global Back up/Restore/Eject buttons, every card state renders, ⋯ menu reaches all moved settings.

### S4 — Drive-first setup + drive-found screen
§3.3, §3.4 steps 1–2. One setup implementation for first run and "Add backup". Agent may need a small endpoint to report "backups on this drive that this computer doesn't know" (count only). Done when: e2e covers new-drive setup, drive-with-backups → continue, drive-with-backups → new backup.

### S5 — Passphrase suggestion + save sheet
§3.4 steps 3–4 (sheet part). Unit test: generator yields 4 words from the list, uniform choice, OS randomness. Done when: Finish is blocked until "I have saved my passphrase" is ticked; Print and Save as PDF work on all three OSes.

### S6 — Test restore after first backup
Agent: after the first backup of a new backup completes, restore 3 random files (prefer small, varied folders) into a temp dir, compare content hashes with the originals, delete the temp dir, record the result in the backup's status. UI shows "Your backup works" or a problem card with "Try again". Also offered later as ⋯ "Check that restore works". Never write outside the temp dir; never touch originals. Done when: e2e asserts the result on all OSes.

### S7 — Restore redesign
§3.5. Reuse the existing browse/restore endpoints. Search can be client-side over the loaded tree. Done when: e2e restores 2 picked files into the default Desktop folder and a chosen folder; overwrite protection still tested.

### S8 — Settings
§3.6. Done when: no Save buttons, Advanced view deleted, every moved option reachable from a card menu, config file format unchanged (or migrated with a test).

### S9 — Recovery passphrase + change passphrase
restic multiple keys (`key add` / `key remove` / `key list`), passphrases only via env/stdin.
- *Save recovery passphrase…*: generates a second 4-word passphrase, adds it as a key, shows the sheet with "Everyday passphrase" and "Recovery passphrase". The recovery passphrase must open the backup wherever a passphrase is asked (check how the drive marker maps passphrases to backups — may touch the drive format: follow §2).
- *Change passphrase…*: current → new (suggested) → add new key → verify it opens → remove old key → update keychain if remembered → offer new sheet. Safe to unplug at any step (never remove the old key before the new one is verified).
Done when: unit + e2e cover add/verify/remove, unplug mid-change leaves at least one working passphrase, compat test with a 1.0 drive.

### S10 — Freeze cleanup after suspicious changes
When the shrink warning fires, or a backup sees an unusually large share of files changed (start: > 30 % and ≥ 200 files modified; owner may tune), set a per-backup "hold": **no version thinning and no delete-oldest-when-full** until the user confirms on the card ("Many files changed or disappeared since the last backup. Old versions are kept safe until you check. [Everything is fine] [Restore files]"). If the drive is too full during a hold, stop and say so; never delete old versions to make room. Done when: unit tests for the trigger, e2e for hold → confirm → cleanup resumes. User guide: "Old versions are never auto-deleted after a mass change".

### S11 — Errors, tray, startup
- Every error the UI can show maps to one plain sentence + one fix button (drive read-only → "How to fix"; wrong passphrase → "Try again" / "Use recovery passphrase"; drive full → "Free up space" / "Choose what to keep"). No raw OS/restic text in the UI (keep it in logs).
- Tray icon states: idle, backing up, problem, overdue.
- After setup, Aegis starts minimized to tray at login; the window opens only when something needs the user.
- Uninstall/About text: "Your backups on the drive stay; any computer can restore them."

### S12 — Report a problem
Settings → "Report a problem" (and the problem card's secondary action):
1. Report: app version, OS + version, drive filesystem, backup count, last ~100 log lines. **Scrub** home paths and file/folder names (`<home>`, `<file>`); test asserts scrubbing.
2. Preview the user can read/edit.
3. **Report on GitHub** → `https://github.com/stcksmsh/aegis/issues/new?template=bug.yml&labels=bug&title=…&body=…` (URL-encoded, under ~6 000 characters, body says "attach the full log file"); **Save full log…** → scrubbed full log to a user-picked file; **Email instead** → `mailto:` (owner provides the address).
4. `.github/ISSUE_TEMPLATE/bug.yml` (what happened, expected, report paste, OS dropdown) and `config.yml` linking to Discussions.
No tokens, no server, nothing sent without the user clicking.

### S13 — Referral + donations
- Restore kit README (all languages) and passphrase sheet: one closing line "Made with Aegis — free at kostavukicevic.com/aegis". No tracking parameters.
- `.github/FUNDING.yml` (owner fills in Sponsors once approved) and Settings "Support Aegis" linking to the same page. No donation prompts in popups or notifications.

### S14 — MSIX for the Microsoft Store (spike first)
1. Spike (time-boxed): package the built app as MSIX with Microsoft's `winapp` CLI, install on the Windows VM, full backup + restore. Check: bundled restic launches; 127.0.0.1 API works; drive-arrival events arrive; config/log locations under MSIX AppData redirection; Credential Manager works; start-at-login via MSIX `StartupTask`.
2. Store flavour: **built-in updater disabled** behind a compile-time flag; otherwise identical.
3. CI job producing the unsigned `.msix` as a release artifact. **Package identity values come from Partner Center via the owner; never invent them.**
Report spike findings to the owner before steps 2–3 if anything in step 1 fails.

### S15 — Docs and release
`docs/USER_GUIDE.md` (new flows, recovery passphrase, test restore, freeze-cleanup, report a problem), README screenshots/GIF (re-record with the demo script), CHANGELOG, compat notes. Bump to 1.1.0 and tag after the owner's hands-on check on Linux, Windows VM and Mac.

## 5. Owner actions

- Microsoft Partner Center: reserve the app name (after the rename decision), paste package identity into the S14 PR.
- GitHub Sponsors; support email for S12.
- Hands-on test of each B/C/D group on all three machines.

## 6. Non-goals for 1.1

Network/NAS/cloud targets, two-way sync, whole-system images, phone apps, own crypto, accounts, telemetry, servers, the rename, encrypted backup names, Explorer/Finder integration, two-drive rotation.

## 7. Later (1.2 candidates, do not start)

Two-drive rotation with reminders; file version history search; drive-full forecast; "set this up for someone else" helper mode; winget manifest; Flathub; SignPath signing for the direct .exe; rename.
