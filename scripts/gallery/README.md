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
| `home-menu-open.png` | Home, a card's ⋯ menu opened with the keyboard |
| `home-menu-escape.png` | Same menu closed with Escape; fails unless focus is back on ⋯ |
| `home-menu-rename.png` | Rename from the second card's ⋯ menu, saved |
| `home-menu-mouse-folders.png` | Folders… from the second card's ⋯ menu with the mouse, as Safari handles focus; Documents unticked, saved |
| `home-menu-save-details.png` | Save drive details from the second card's menu (mouse), folder picker answered |
| `home-menu-forget.png` | Forget on this computer from the second card's menu (mouse), name typed; the card goes |
| `home-menu-delete.png` | Delete from drive from the second card's menu (mouse), name typed; the card goes |
| `home-back-up-from-card.png` | Back up now on the second card; only its request starts a backup |
| `home-restore-from-card.png` | Restore on the second card, its backup list loaded |
| `home-long-names.png` | Home, a ~60-character backup name, folder name and drive name |
| `setup-1-folders.png` | First-run setup, step 1: folders |
| `setup-2-passphrase.png` | First-run setup, step 2: passphrase typed in |
| `setup-3-drive.png` | First-run setup, step 3: drive chosen, named |
| `setup-3-drive-long-names.png` | Step 3 with a ~60-character drive name and backup name |
| `setup-4-sheet-offer.png` | After setting up the drive: the "Print passphrase sheet" offer |
| `setup-4-done.png` | First-run setup, step 4: what happens next |
| `add-backup.png` | Add backup, a new USB drive plugged in |
| `restore-tree.png` | Restore, backups listed, Documents opened, one file checked |
| `settings.png` | Settings |
| `home-sr.png` | Home (up to date) in Serbian |
| `home-sr-800x600.png` | Home (up to date) in Serbian in an 800×600 window |
| `setup-1-folders-sr.png` | Setup step 1 in Serbian |
| `home-dark.png` | Home (up to date), system in dark mode |
| `setup-1-folders-dark.png` | Setup step 1, system in dark mode |
| `home-800x600.png` | Home (up to date) in an 800×600 window |
| `setup-1-folders-800x600.png` | Setup step 1 in an 800×600 window |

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
- Optional: `lang: "sr"`, `dark: true`, `size: [800, 600]`.
- Add the file to the table above.

## Added by later slices

These screens don't exist in the current UI yet; the slice that builds each adds its state:

- Drive with backups found ("This drive already has N backups") — S4
- Dialogs added to the "⋯" menu — S8
- Setup steps of the drive-first flow (Drive · Folders · Passphrase · Done) — S4, S5
- First backup with test restore, "Your backup works" — S6
- Restore redesign (when / what / where) — S7
- Errors with a fix button — S11
- Report a problem — S12
