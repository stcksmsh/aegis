# Changelog

## Unreleased

- **Try new versions early**, a new switch in Settings under Updates, also gets you beta versions. If you installed a beta version of Aegis, the switch starts on and Aegis keeps getting betas by itself, also after the final version. With it off, you get only final versions.
- Aegis no longer misses an update when one of the places it checks for updates can't be reached.
- Backups leave out the contents of folders that programs mark as temporary caches; a marked folder you pick yourself is still backed up.
- If Aegis is open behind other windows when a problem appears, its taskbar button now flashes.
- Aegis speaks Spanish.
- To erase a drive, you type the confirm word in the app's language (for example ELIMINAR in Spanish, RADERA in Swedish); ERASE works only in English.
- Macs: backups are still recognised as this computer's after joining a different network.
- New light look; the dark look follows your computer's setting.
- New home screen: one card per backup that says how it is doing, with its own Back up now, Restore and ⋯ menu; the plugged-in drive shows its free space and Eject at the top; Settings is behind the gear.
- Setting up a backup starts with the drive: four steps (Drive, Folders, Passphrase, Done) with Back and Continue, the same for the first run and for Add backup. Each drive says whether it works on Windows, Mac and Linux; a disk inside the computer is marked and never picked for you. Your own folders are chosen with the folder picker.
- Plugging in a drive with backups made on another computer asks what to do: get files back from one of them, continue one of them on this computer, or start a separate new backup. Getting files back never backs up into that backup. Nothing on the drive changes until you choose.
- Setting up a backup shows each drive's size and free space, and each folder's size and number of files. If the ticked folders won't fit on the drive, Aegis says which folder is biggest and waits until you untick a folder or choose a bigger drive.
- Setting up a backup suggests a passphrase of four random words (Suggest another gives new ones; you can still type your own). The last step shows it on the passphrase sheet to print, and Finish waits until you tick that you have saved it. The first backup starts right away, while you save the passphrase.
- New Restore page: When, What and Where side by side. The latest backup is picked and its times load by themselves; get back everything or pick files (with a search); files go into a new "Restored" folder on your Desktop unless you choose another folder. The bar at the bottom says how many files and how big.
- The passphrase sheet can be saved as a PDF file: Save as PDF… next to Print… suggests your Documents folder and a file name, and says where it saved it. On Mac, Print… opens the system print panel.

- Saving the passphrase sheet twice in a row no longer fails.
- After the first backup, Aegis gets a few files back from the drive and compares them with yours, then says **Your backup works** (or that something is wrong). Run the check again anytime from the backup's ⋯ menu: **Check that restore works**.
- Settings now hold only what is the same for the whole computer: language, start at login, light or dark look, and how updates install. Each change is saved at once. Folders to skip, cleanup, reminders and the passphrase choice belong to each backup, so "Ask for my passphrase every time" on a new backup no longer forgets the passphrases of your other backups. Your earlier settings are copied to every backup.
- Each backup's options are in its ⋯ menu: Folders… (with More options for files to back up or skip), Cleanup of old versions…, Reminders and automatic backups…, Checks… (including Check this backup thoroughly, once, now) and Print passphrase sheet…. Each change is saved at once. A backup opened with Get files back has its own ⋯ menu on the Restore page. Open log files moved to the bottom of Settings.
- Old versions are never deleted automatically after many files change at once. When many files changed or disappeared since the last backup, the backup's card says old versions are kept safe until you check, with **Everything is fine** and **Restore files**. Until then backups keep running but nothing old is cleaned up; on an almost full drive the backup stops and says why instead of making room.
- A backup's ⋯ menu has **Save recovery passphrase…**, which shows a second passphrase of four words once (it also opens the backup, in case the everyday one is lost) and prints it on a sheet titled "Recovery passphrase", and **Change passphrase…**, which suggests a new passphrase and offers its sheet when done. If you unplug the drive while the passphrase changes, the old or the new one still opens the backup. If a remembered passphrase stops working when the drive is plugged in (it was changed on another computer), Aegis asks for it once and remembers the new one.
- When a backup doesn't finish, its card says what went wrong in plain words with a button that fixes it: **How to fix** for a drive that can't be written to, **Try again** or **Use recovery passphrase** for a wrong passphrase, **Choose what to keep** or **Free up space** for a full drive, **Choose folders**, **Reinstall Aegis**, **Check again**. Each backup keeps its own problem, also after a restart: another backup on the same drive going fine no longer hides it.
- A running backup can be stopped with **Stop** on its card. Stopping isn't a problem: the card goes back to how it was, with a short note. A backup cleaning up old versions finishes first.
- **Up to date** shows only while the last backup is recent (within the reminder, or a week); after that the card says how long ago.
- A new look for the passphrase sheet: the passphrase in a framed box in large letters, numbered steps for getting files back, and a QR code to the Aegis help and download page. When Aegis is not in English, the headings, the warning and the steps also have the English text under them, for whoever finds the sheet. It fits on one A4 or Letter page.
- The tray / menu bar icon shows how your backups are doing: an arrow while backing up, an orange dot when a backup is past its reminder, a red dot when one needs you. Pointing at it says the same in words, with the backup's name.
- **Report a problem…** in Settings (and **Report this problem** on a card whose problem Aegis can't fix) shows a short report with names, file names and drive names taken out. Edit it, then **Report on GitHub** or **Email instead**; **Save full log…** saves the log to attach. Nothing is sent until you click.
- Aegis's window opens by itself only when a backup needs you (wrong passphrase, old versions kept after many changes, a drive that can't be written to or is full, folders not found), once per problem. Started at login, it otherwise stays in the tray.
- Settings and the user guide say that your backups on the drive stay safe if you remove Aegis, and the guide explains how to remove Aegis and its settings.
- A quiet **Support Aegis** link at the bottom of Settings opens the page where you can support Aegis's development. The instructions on the drive (README.txt) end with where Aegis comes from.
- Continuing a backup this computer made before (for example after its settings were reset) keeps this computer's last backup time (instead of "Never") and the folders it was backing up, leaving out folders that are gone. Its first backup here still checks that files come back.
- The Serbian instructions on the drive (PROCITAJ.txt) now show č, ć, š and ž correctly in Notepad on older Windows. Drives get the fixed file at their next backup.

<!-- Restore at Microsoft Store launch:
- On Windows, Aegis is also in the Microsoft Store as **Aegis Backup**. Installed from the Store, it updates through the Store, so its Settings have no update choices.
-->

## 1.0.1 (2026-12-06)

- Aegis speaks Swedish. More languages appear as soon as volunteers finish translating them.
- On Linux, a plugged-in drive is now noticed about 10 seconds faster.
- On Windows and macOS, a plugged-in drive is now noticed right away instead of up to 3 seconds later.
- The passphrase sheet offer after setup says "Not now" instead of "Cancel".
- When the backup drive is almost full, Aegis deletes the oldest backups before backing up (never the 3 newest) and tells you. Turn it off in Settings: "Delete the oldest backups when the drive is full".
- After a backup, Aegis warns you when a folder has far fewer files than at the last backup, so files deleted by mistake can be restored from an earlier backup in time.

## 1.0.0 (2026-11-21)

- New logo and app icon; a monochrome menu-bar icon on macOS.

- One drive can hold several separate backups (e.g. one per company), each with its own passphrase. Typing a passphrase finds its backup; a passphrase that opens none asks before creating a new one.
- Every backup drive now carries an AEGIS-RESTORE folder: restore your files on any Windows, Mac or Linux computer without Aegis (instructions in English, plus Serbian when Aegis is set to Serbian).
- Cleaning up old backups only touches this computer's backups, so several computers can share one drive safely.
- Settings saved by a newer Aegis version are kept when an older one runs.
- Hand a backup over to another computer: type the passphrase there, Aegis shows which folders the old computer backed up, and both computers' history stays restorable. The Restore page shows which computer made each backup.
- "Discontinue drive" is now "Forget on this computer", with a reminder to delete local copies when handing over.
- Print a passphrase sheet, offered once right after a new backup is set up (name, a blank for the passphrase, how to get files back, in your language). It opens inside Aegis with a Print button, so it doesn't depend on which app your computer uses for web pages.
- Automatic updates (signed): fixes for your version install by themselves when Aegis is idle, never during a backup or restore. Newer versions are offered with one click; security releases install automatically; a new major version never installs by itself. Policy: `update_policy` in the config (`security` default, `all`, `off`).

- The passphrase is asked for only when it's needed, and kept only after it worked. The choice between remembering it and typing it every time is in Settings.
- Settings and Advanced each save only their own fields and keep what you typed while the page refreshes. Advanced is its own page.
- The dashboard shows how the last backup went ("Last backup finished today at 14:02. Everything was saved."), with a progress bar while it runs.
- Restore: **Browse…** to pick the folder, and **Stop restore** to stop one (files restored so far are kept).
- Setup: plainer drive list and steps; setting a drive up again keeps its name and history. "Export recovery kit" is now **Save drive details** (Advanced).
- Erasing a drive asks with a red **Erase drive** button that names the drive. "Forget and erase" erases first, so a failed erase leaves the drive listed.
- Error messages for opening, erasing and updating say what to do next. A failed update can be tried again.
- A backup's name is just **Name** everywhere; **Rename** sits with each drive.
- A backup folder that was moved or deleted no longer looks like "files were open": the backup saves the rest and names the missing folders.
- Only the signed updater offers updates; the separate "Download" bar is gone.
- Old backups are cleaned up by default (one per day for 7 days, per week for 4 weeks, per month for 12 months, always the 3 newest), so the drive stops filling up; deleted files stay restorable for up to a year. A folder removed from the backup list is now cleaned up too (before, its backups were kept forever).
- Aegis speaks Serbian: pick English, Српски (Cyrillic) or Srpski (Latin) under Settings → Language, or let Aegis follow your computer's language. Screens, notifications, the tray menu and the passphrase sheet all switch. Volunteers can add languages (docs/TRANSLATING.md).
- Windows: notifications show as Aegis instead of Windows PowerShell.
- Each backup has its own card on the dashboard (Back up now, Restore…, its own progress) instead of a "Backup on this drive" list. Backups on the same drive run one after another; **Back up all** starts them all. Restoring one backup works while another backs up.
- Setting up with the passphrase of a backup this computer already uses adds the chosen folders to that backup and lists which ones were added (before, it silently renamed it and replaced its folders).
- After folders are added to a backup (Edit folders, or that passphrase), it is backed up right away so they're included.
- "Add drive" is now **Add backup**, and "Your drives" **Your backups**: what you add is a backup, on a new drive or one that already has backups.
- **Delete from drive** removes one backup and its files from a drive that holds several; the others stay.
- The tray menu shows the plugged-in drive by name with its backups (back up one or all) and can eject it; ejecting from the tray needs no extra confirm and reports the result as a notification.
- Folders: **Browse…** fills in the location (and a name), **Add** adds it (a folder still in the box is added on Next, Set up or Save); a folder or name can't be added twice; added folders can be renamed.
- A theme button (match system / light / dark). On Linux, dark desktop themes are now detected.
- Erasing a drive removes the backups that were on it from Aegis (before, they stayed listed and failed to open).
- Linux: **Open Aegis** in the tray brings the window to the front, also when it was minimized or behind other windows.
- Linux: plugging in a drive while Aegis runs is noticed again (before, only drives already plugged in when Aegis started were seen, so backup-on-insert and "drive connected" never fired).
- Linux: notifications (backup started/finished, drive connected, reminders) now show on GNOME; before, the desktop removed them right away.
- Keyboard and screen readers: drive cards open with the keyboard, focus isn't lost while lists refresh, and dialogs block the page behind them. Better contrast in the light theme.

## 0.2.0 — internal, never released

- UI now follows your system's light/dark theme automatically.
- Passphrase fields have a show/hide toggle and a strength meter ("Too short" / "Okay" / "Strong"); a new passphrase must be at least 8 characters.
- Advanced page: "Retention policy" renamed to "Clean up old backups" with plain labels for each field; fixed the misaligned "Deep verification" checkbox.
- Accessibility: visible focus outlines, screen-reader labels on form fields, live status/progress announcements, and a modal that traps Tab, closes on Escape, and returns focus to what opened it.
- Empty states: "Add drive" button when no drives are set up yet; "No backups on this drive yet" when restoring from an empty drive.
- Window has a minimum size (900x640) and the layout no longer breaks or scrolls sideways at that size.
- Backup reminders: notifies once a day if a trusted drive hasn't backed up in a while (Settings; default 7 days, 0 = off).
- Optional periodic backups while a drive stays plugged in, on top of the usual backup-on-insert (Settings, 0 = off).
- Dashboard shows free/total space on the connected drive, with a warning when it's almost full; notifies after a backup if under 10% free.
- New configs now skip common junk by default (`node_modules`, `.cache`, `*.tmp`, `Thumbs.db`, `.DS_Store`, `$RECYCLE.BIN`, `.Trash*`, Office lock files).
- Restore never overwrites files already in the target folder.
- Automated end-to-end tests (backup → browse → restore) on Windows, macOS and Linux in CI.
- Restore shows progress and a clear result, opens the restored folder, lists newest backups first, and accepts `~/` folders.
- Fixed: restoring selected files on Windows restored nothing; backup details (file count/size) never loaded; Cancel on restore/eject confirmations was ignored; drive space could show the wrong disk.
- Restore: get back just some files. Browse a backup's folders and check the files/folders you want, instead of restoring everything.

- Desktop app now runs the backup agent itself — no separate service or terminal needed.
- Tray / menu-bar icon: closing the window keeps Aegis watching for your drive.
- Windows and macOS support (drive detection, eject, notifications).
- restic bundled in installers (pinned version, checksum-verified at build).
- Release pipeline: pushing a `v*` tag publishes installers for Windows, macOS, Linux.
- Security: local API only accepts requests from the Aegis app (blocks websites from talking to it).
- Docs: user guide for non-technical users, contributing guide.
- Restores land as `<folder>/Documents/...` instead of the full original path.
- Clear messages for wrong passphrase and partial backups (files in use); plain-language text across the app.
- Single instance; starts at login (can be turned off in Settings).
- Tray menu shows last backup / progress and has "Back up now"; update-available banner; "Open log files" for support.

## 0.1.0

- Initial agent + UI scaffolding (Linux only).
