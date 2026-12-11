# UI state gallery

One picture per screen state, so a pull request that changes the UI shows what it looks like.
`gallery.js` opens the real screens (`apps/ui/frontend/index.html`) in headless Chrome. Every
call the page makes to the agent is answered from fixtures in `states.js`, in the same shapes
`apps/agent/src/ipc.rs` returns; no agent, drive or restic is needed. The page's clock is fixed
(12 March 2026, 15:00 UTC), animations are off, and texts come from `locales/*.json` the way
the agent serves them.

CI runs it on Linux (the `gallery` job) and uploads the pictures as the artifact `ui-gallery`.

## Run it

```sh
npm ci --prefix scripts/gallery && node scripts/gallery/gallery.js
```

Pictures go to `target/gallery/<state>.png`. Needs Google Chrome at `/usr/bin/google-chrome`
(or set `CHROME=/path/to/chrome`). `node scripts/gallery/gallery.js home-dark settings` captures
only the states named.

The script exits non-zero when any state can't be reached: a selector it waits for doesn't
show up within 5 s, the page throws or logs an error, the page calls the agent at an endpoint
the state has no fixture for, or the "Can't connect to Aegis" banner is showing.

### The real passphrase sheet

The states above show the app's dialogs with a stand-in sheet. To capture the sheet the agent
really makes, write it first, with made-up words:

```sh
AEGIS_SHEET_PREVIEW=1 cargo test -p aegis-agent sheet
```

That writes `target/sheet-preview/{en,sr,recovery,blank,sv-long}.html` (English with words,
Serbian with the English lines, recovery, blank to write on, Swedish with a long name and
drive). The gallery then also saves `sheet-<file>.png`: the sheet at A4 width, as the app's
preview shows it. Such a state fails if the sheet loads anything from outside (it must print
offline) or prints on more than one A4 or one Letter page. CI doesn't build the agent in the
gallery job, so these pictures are local only.

## States

| File | What it shows |
|---|---|
| `home-no-backups.png` | Home, nothing set up yet |
| `home-waiting-for-drive.png` | Home, 1 backup, its drive not plugged in |
| `home-waiting-overdue.png` | Home, 1 backup, drive not plugged in for longer than the reminder |
| `home-up-to-date.png` | Home, 1 backup, drive plugged in, last backup finished today |
| `home-backing-up.png` | Home, a backup running at 42 % |
| `home-backing-up-starting.png` | Home, a backup just started, no progress reported yet |
| `home-other-drive-busy.png` | Home, two drives plugged in, a backup running on the other one; Back up now stays on |
| `home-problem.png` | Home, the last backup failed (drive unplugged during the backup) |
| `home-problem-second-backup.png` | Home, 2 backups on one drive, the second one's last backup failed; the first stays up to date |
| `home-three-backups.png` | Home, 3 backups: up to date, backing up, not connected |
| `home-low-space.png` | Home, the plugged-in drive has less than 10 % free |
| `home-new-drive.png` | Home, a USB drive plugged in that has no backup yet |
| `drive-found-1.png` | A drive plugged in with 1 backup made on another computer: the drive name and the three choices |
| `drive-found-3.png` | The same with 3 backups |
| `drive-found-first-run.png` | First run with such a drive: this screen instead of setup |
| `drive-found-not-now.png` | After Not now: home, and the screen stays away while the drive stays plugged in |
| `drive-found-continue.png` | Continue a backup here: fails unless the setup request adopts a backup (no `new_instance`, no folders); home lists it and says which computer used it |
| `drive-found-get-files-back.png` | Get files back: fails unless the setup request carries `restore_only: true` and the version list asks for that backup with the passphrase just typed; lands on Restore |
| `drive-found-continue-join.png` | Continue with a passphrase this computer already uses: fails unless the setup request carries no folders; the dialog says nothing was added |
| `restore-only-menu.png` | A backup opened with Get files back: its ⋯ menu in Restore lists only Check that restore works, Print passphrase sheet, a line and Forget on this computer |
| `drive-found-get-files-back-then-back-up.png` | Get files back, then Back up now on this computer's own backup: fails unless that backup request carries no passphrase from the other computer |
| `drive-found-new-backup.png` | Start a new backup: setup step 1 with the drive picked |
| `drive-found-new-backup-done.png` | Start a new backup with your own passphrase, the whole walk-through; fails unless the setup request carries `new_instance: true`. Ends on step 4 |
| `home-menu-open.png` | Home, a card's ⋯ menu opened with the keyboard; fails unless it lists Folders, Cleanup of old versions, Reminders and automatic backups, Checks, Check that restore works, Print passphrase sheet, Save recovery passphrase, Change passphrase, Save drive details, Rename, a line, Forget on this computer, Delete from drive, in that order |
| `home-menu-passphrase.png` | Home, a card's ⋯ menu: Save recovery passphrase… and Change passphrase… right after Print passphrase sheet… |
| `recovery-first.png` | Save recovery passphrase…, remembered backup, none made before: what it is for, no passphrase asked |
| `recovery-first-again.png` | The same, one made before and the passphrase not remembered: the earlier sheet stops working; the passphrase is asked for |
| `recovery-words.png` | The recovery passphrase, shown once; fails unless the request carries no passphrase |
| `recovery-words-dark.png` | The same in dark mode, the earlier one kept: the quiet line says it still works |
| `recovery-sheet.png` | Its sheet: fails unless asked for with the words and `kind: "recovery"` |
| `change-form.png` | Change passphrase…: current passphrase, the new one filled with a suggestion, the quiet warning |
| `change-late-suggestion.png` | A suggestion arriving after the user typed their own new passphrase: what they typed stays |
| `change-wrong-passphrase.png` | A wrong current passphrase: said on that field, the dialog stays |
| `change-same-passphrase.png` | The new passphrase equals the current one: said in plain words on that field |
| `change-done-recovery-kept.png` | Changed: the new passphrase, the recovery one still works, other computers ask for the new one |
| `change-done-remembered.png` | Changed on a remembered backup: a confirm step first; this computer remembers the new one |
| `home-hold.png` | Home, many files changed at the last backup: the card says old versions are kept, with Everything is fine and Restore files |
| `home-hold-dark.png` | `home-hold` in dark mode |
| `home-hold-drive-full.png` | Held, and the drive almost full: the backup stopped instead of deleting old versions; the warning stays |
| `problem-read-only.png` | The drive can't be written to: How to fix (steps for this computer's system) and Try again |
| `problem-wrong-passphrase.png` | Wrong passphrase: Try again and Use recovery passphrase, each asking for it |
| `problem-drive-full.png` | The drive is full: Choose what to keep opens Cleanup of old versions; Free up space |
| `problem-unplugged.png` | The drive was unplugged during the backup: Back up now |
| `problem-folders-not-found.png` | The folders to back up are gone: Choose folders opens Folders… |
| `problem-engine-missing.png` | Aegis is damaged: Reinstall Aegis opens the download page; fails unless it asks the app to |
| `problem-check-failed.png` | Check that restore works failed: Check again |
| `problem-unknown.png` | A problem with no code: plain words, Try again and Report this problem, nothing from the system shown |
| `problem-report.png` | Report this problem on a card opens Report a problem; the link shows only for problems Aegis can't name |
| `report-dialog.png` | Report a problem from Settings in the app: the report with names taken out, Save full log…, Email instead, Report on GitHub (opens GitHub) |
| `report-dialog-sr.png` | The same in Serbian after Email instead: says to write to the support address if no email opened |
| `report-too-long.png` | Report on GitHub with text too long for a link: says to save the full log and attach it |
| `problem-two-backups-one-failing.png` | 2 backups on one drive: the first failed, the second then backed up fine; the first keeps its problem |
| `problem-two-at-once.png` | 2 backups fail at the same time (drive full, wrong passphrase): fails unless a screen reader is told both problems, one line each, in the order of the cards |
| `backup-stopped.png` | Stop clicked: fails unless the request names that backup; the card is back as before with "Stopped" |
| `home-backing-up-stop.png` | A backup running: the quiet Stop button |
| `home-up-to-date-expired.png` | Last backup older than the reminder: no "Up to date", how long ago it was instead |
| `home-hold-confirmed.png` | Everything is fine clicked: fails unless the request names the backup; the warning is gone |
| `home-menu-escape.png` | Same menu closed with Escape; fails unless focus is back on ⋯ |
| `home-menu-rename.png` | Rename from the second card's ⋯ menu, saved |
| `home-menu-mouse-folders.png` | Folders… from the second card's ⋯ menu with the mouse, as Safari handles focus; Documents unticked, saved |
| `home-menu-save-details.png` | Save drive details from the second card's menu (mouse), folder picker answered |
| `home-menu-forget.png` | Forget on this computer from the second card's menu (mouse), name typed; the card goes |
| `home-menu-delete.png` | Delete from drive from the second card's menu (mouse), name typed; the card goes |
| `home-menu-folders-more.png` | Folders… in the app: Add folder answered by the folder picker, More options open with the files to back up typed and the files to skip filled in |
| `home-menu-cleanup.png` | Cleanup of old versions: days changed to 14 shows "✓ Saved"; fails unless the whole cleanup rule went to the second backup only |
| `home-menu-cleanup-all-zero.png` | Cleanup of old versions with every number at 0: says only the 3 newest backups are kept |
| `home-menu-cleanup-two.png` | Cleanup of old versions: two numbers changed before the first save answered; fails unless the second save still carries the first change |
| `home-menu-cleanup-too-big.png` | Cleanup of old versions: a number above the field's limit is refused in plain words and nothing is sent |
| `home-menu-cleanup-negative.png` | Cleanup of old versions: a negative number is refused in plain words and nothing is sent |
| `home-menu-reminders.png` | Reminders and automatic backups: reminder after 3 days saved, then "Ask for it every time"; fails unless each went to the second backup only |
| `home-menu-checks-running.png` | Checks while that backup is being checked thoroughly: the button waits, progress shows |
| `home-menu-checks-done.png` | Checks: Check this backup thoroughly clicked, the result shows in the dialog; fails unless focus stayed in the dialog and Escape closes it |
| `home-menu-checks-away.png` | Checks for a backup whose drive isn't plugged in: the check waits for the drive |
| `home-back-up-from-card.png` | Back up now on the second card; only its request starts a backup |
| `home-restore-from-card.png` | Restore on the second card, its backup list loaded |
| `home-long-names.png` | Home, a ~60-character backup name, folder name and drive name |
| `setup-first-run.png` | First run: New backup opens by itself on step 1 (Drive); Back is disabled |
| `add-backup.png` | Add backup in the header, a new USB drive plugged in |
| `add-backup-from-empty-home.png` | Add backup on the empty home |
| `setup-1-drives.png` | Step 1: an exFAT stick (picked), an NTFS disk and this computer's own disk, with their badges, sizes and free space |
| `setup-1-no-drive.png` | Step 1, no drive plugged in; Continue disabled |
| `setup-1-erase.png` | Step 1, "Erase a drive first…" opened; Continue asks for ERASE |
| `setup-1-long-drive-name.png` | Step 1 with a ~60-character drive name |
| `setup-1-drive-unplugged.png` | The drive is unplugged on step 2: back to step 1, folder choices kept |
| `setup-2-folders.png` | Step 2: the three usual folders with their sizes and file counts, and the free-space bar |
| `setup-2-counting.png` | Step 2 while the folders are still being counted |
| `setup-2-counting-continue.png` | Continue clicked while counting: waits for the sizes, they fit, it goes on |
| `setup-2-counting-does-not-fit.png` | Continue clicked while counting, the sizes don't fit: stays on step 2 with the message |
| `setup-2-counting-unplugged.png` | The drive unplugged during that wait and plugged back in: Continue works on both steps |
| `setup-2-counting-back.png` | Back during that wait, then Continue: the old wait doesn't skip ahead |
| `setup-2-folder-deleted.png` | The too-big folder was deleted meanwhile: back in the window, it counts as empty and Continue is on |
| `setup-2-does-not-fit.png` | The ticked folders don't fit: the message names Pictures; Continue disabled |
| `setup-2-does-not-fit-unticked.png` | Pictures unticked: it fits again and Continue is back on |
| `setup-2-added-folder.png` | Step 2 with a folder added from the picker |
| `setup-2-nothing-ticked.png` | Step 2 with nothing ticked; Continue disabled |
| `setup-2-picked-documents.png` | Step 2, the home's Documents picked again: its card is ticked, not added twice |
| `setup-2-long-name.png` | Step 2 with a ~60-character backup name typed |
| `setup-3-passphrase.png` | Step 3: the suggested passphrase |
| `setup-3-suggested.png` | Step 3 after "Suggest another": a different suggestion, "Very strong", Remember ticked |
| `setup-3-own-passphrase.png` | Step 3, "Use my own passphrase instead": both fields typed, the strength meter |
| `add-backup-ask-every-time.png` | Add backup with "Remember it" unticked while another backup remembers its passphrase; fails unless setup carries that choice for the new backup only and no app-wide setting is saved. Ends on step 4 |
| `setup-4-finish-disabled.png` | The whole walk-through; fails unless the setup request carries the drive, the ticked folders, the name and the suggestion. Step 4: the passphrase to save, the first backup at 78%, Finish disabled |
| `setup-4-saved.png` | Step 4 with "I have saved my passphrase" ticked: Finish enabled |
| `setup-4-finished.png` | After Finish: home, and no passphrase left on the page |
| `setup-3-continuing.png` | Add backup on a drive with another computer's backup (after "Not now"): step 3 asks for that backup's passphrase in one field: no suggestion, confirm field or meter |
| `setup-3-continuing-done.png` | That passphrase opens the backup: "What happens next", no save step |
| `setup-3-continuing-separate.png` | The passphrase opens none of the backups and "Create separate backup" is chosen: nothing is sent yet, step 3 starts over with a suggestion, and Continue makes the new backup with it |
| `setup-4-print.png` | Step 4, Print: the sheet with the passphrase on it; fails unless the request carries it. Outside the desktop app there is no Save as PDF (the other step 4 states fail if it shows) |
| `setup-4-app.png` | Step 4 in the desktop app: Print and Save as PDF, which was clicked and says where it saved |
| `sheet-app.png` | The sheet dialog in the desktop app: Print and Save as PDF, clicked |
| `restore-versions.png` | Restore opened from Family laptop's card: the latest version picked by itself, versions grouped by day with "Show older (3 more)", Everything chosen, "Restored <date>" on the Desktop, the bar saying what comes back with "Restore everything" |
| `restore-pick-search.png` | Pick files: two files in Documents ticked and Documents half-ticked, "Restore 2 files", the search "scan" narrowing the list with its note about opened folders only, and a folder the user chose with "Use a new folder on the Desktop" offered |
| `restore-no-drive.png` | Restore with the drive gone: the hint to plug it in, no versions listed, "Restore everything" disabled |
| `restore-running.png` | Restore everything, running: the wait screen with its message and Stop |
| `restore-short-window.png` | Restore with the plug-in hint in a 900×540 window, shorter than the screen needs (fails unless the page scrolls): all three columns at least 300 px tall with full rounded borders, the bar flush with the window bottom |
| `tray-states.png` | 3 backups: one failed (drive full), one backing up, one past its reminder. Fails unless the tray's state rule gives problem over backing up over past the reminder over idle, with the right line, and names only the problems that open the window (not an unplugged drive) |
| `settings.png` | Settings in the desktop app: This computer (language, start at login, look), Updates (fixes only, ticked), the hint about each backup's menu, the version with Source code, and that backups on the drive stay safe if Aegis is removed |
| `settings-sr.png` | `settings` in Serbian: the line about removing Aegis |
| `home-sr.png` | Home (up to date) in Serbian |
| `home-sr-800x600.png` | Home (up to date) in Serbian in an 800×600 window |
| `home-dark.png` | Home (up to date), system in dark mode |
| `setup-1-drives-dark.png` | Setup step 1, system in dark mode |
| `setup-2-folders-dark.png` | Setup step 2 with an added folder, system in dark mode |
| `home-800x600.png` | Home (up to date) in an 800×600 window |
| `setup-1-drives-sr-800x600.png` | Setup step 1 in Serbian in an 800×600 window |
| `setup-2-folders-sr-800x600.png` | Setup step 2 in Serbian in an 800×600 window |
| `drive-found-sr-800x600.png` | Drive with 3 backups found, in Serbian in an 800×600 window |
| `drive-found-dark.png` | Drive with 3 backups found, system in dark mode |
| `setup-3-suggested-sr-800x600.png` | Setup step 3 in Serbian in an 800×600 window |
| `setup-4-sr-800x600.png` | Setup step 4 in Serbian in an 800×600 window: the saved box shows whole above the footer |
| `setup-3-suggested-dark.png` | Setup step 3, system in dark mode |
| `setup-4-dark.png` | Setup step 4, system in dark mode |
| `setup-4-app-dark.png` | `setup-4-app`, system in dark mode |
| `settings-open-logs.png` | Settings in the desktop app: "Having problems? Open log files" in the footer, clicked |
| `settings-dark.png` | `settings`, system in dark mode |
| `settings-saved.png` | `settings` after picking "Also install new features": "✓ Saved" once the agent took exactly that choice |
| `setup-4-app-sr-800x600.png` | `setup-4-app` in Serbian in an 800×600 window |

Pictures are the whole page, except the 800×600 ones, which show only the window.

## Add a state

Add one entry to the `states` list in `states.js`:

```js
{
  name: "home-two-backups-away",             // the file name
  api: (f) => ({                             // answers that differ from baseApi()
    "GET /status": f.status({ backups: [f.backup("b1", "Family laptop"), f.backup("b2", "Work")] }),
  }),
  go: (ui) => ui.see(".backup-card:nth-child(2)"), // reach it; fail if it isn't there
}
```

- `f` builds fixtures in the state's language: `f.status`, `f.backup`, `f.run`, `f.progress`,
  `f.usb`, and `f.t(key)` for texts the agent sends.
- An answer can be a function `(body, api) => json`; it may change `api` so later calls see a
  new state (see `firstRun`, where setting up a drive turns the status into "one backup").
- Each request the page sends with POST is printed under the state's line (passphrases as `***`).
- `go` gets `ui.see(sel)`, `ui.click(sel)`, `ui.type(sel, text)` and `ui.page` (Puppeteer).
  End it by waiting for something only that state shows.
- Optional: `lang: "sr"`, `dark: true`, `size: [800, 600]`, and `inApp: { savedPdf: "name.pdf" }`
  for the page as the desktop app shows it (its commands succeed; Save as PDF answers that name).
- Add the file to the table above.

## Added by later slices

These screens don't exist in the current UI yet; the slice that builds each adds its state:

- First backup with test restore, "Your backup works" — S6
- Restore redesign (when / what / where) — S7
