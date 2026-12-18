# 1.1 hand-test checklist

Tick each box when the result matches "Expected". If it does not, write down what you saw and the Aegis version (Settings, bottom). Run the whole list once per OS.

## Before you start
- A USB stick you can erase, and a folder with a few files to back up (some subfolders, one big file).
- Steps marked **[2nd stick]** need a second USB stick; **[2nd computer]** needs another computer with Aegis.
- Windows: install the MSI or NSIS installer, not both, and not together with the Store version (same port 7878).
- macOS: the build is unsigned. Open it, then System Settings, Privacy & Security, **Open Anyway**.
- Linux: install the .deb or run the AppImage.
- Start from a clean state: no Aegis settings, no earlier backups on the stick.

## 1. First start and setup
- [ ] Open Aegis. Expected: the setup starts, with four steps (Drive, Folders, Passphrase, Done) and **Back** / **Continue** buttons.
- [ ] Plug in the stick. Expected: it shows in the Drive step within a few seconds (Linux/macOS/Windows: note the seconds), with its size and free space.
- [ ] Look at each drive in the list. Expected: each says whether it works on Windows, Mac and Linux. A disk inside the computer is marked and never picked for you.
- [ ] Windows only: also try a USB hard disk or SSD. Expected: it is offered as a drive, not hidden as an internal disk.
- [ ] Pick the stick, Continue. Expected: the Folders step uses the system folder picker and shows each folder's size and number of files.
- [ ] Tick folders bigger than the stick's free space. Expected: Aegis names the biggest folder and Continue waits until you untick one or pick a bigger drive.
- [ ] Untick back to a fitting size. Expected: a fit bar shows it fits; Continue works.
- [ ] Continue to Passphrase. Expected: four random words are suggested; **Suggest another** gives new ones; typing your own works too.
- [ ] Look at the last step. Expected: the passphrase sheet is shown; **Finish** stays off until you tick that you saved the passphrase.
- [ ] Click **Print...**. Expected: Linux/Windows open the print dialog; Mac opens the system print panel.
- [ ] Click **Save as PDF...** (each OS). Expected: it suggests your Documents folder and a file name, saves, and says where. Open the PDF: the passphrase is in a framed box, numbered steps, a QR code, fits one page.
- [ ] Click **Save as PDF...** twice in a row. Expected: both times it saves, no "Couldn't save".
- [ ] Tick the box, Finish. Expected: the home screen has one card for the backup and the first backup is already running (it started while you saved the passphrase).
- [ ] Look at the drive on the stick. Expected: an `.aegis` folder, an AEGIS-RESTORE folder and a README.txt that ends with where Aegis comes from ("Made with Aegis"). No passphrase anywhere.

## 2. Backing up
- [ ] Wait for the first backup to end. Expected: the card says it finished and everything was saved; progress bar while running.
- [ ] Right after, watch the card. Expected: Aegis checks that files come back, then says **Your backup works**.
- [ ] Quit and restart Aegis. Expected: "Your backup works" is still shown.
- [ ] Card menu (the three dots), **Check that restore works**. Expected: runs again and says it works.
- [ ] Add a file, click **Back up now**. Expected: progress, then "Up to date". After a restart the card still shows the last result.
- [ ] Start a big backup, click **Stop**. Expected: stops, card goes back to how it was with a short note; not shown as a problem.
- [ ] Start a backup and unplug the stick. Expected: a plain-words problem on the card, earlier backups intact; plug back in and **Back up now** on the card works.
- [ ] Top of home screen with the stick in. Expected: its free space and **Eject**. Click Eject: Aegis says it is safe to unplug.

## 3. Plug-in timing and automatic backup
- [ ] Open the backup's three dots, **Reminders and automatic backups...**; turn on backing up when the drive is plugged in.
- [ ] Unplug, plug in again and time it. Expected: Aegis notices the stick right away (Windows/macOS) or a few seconds after (Linux; time it and write it down); the backup starts by itself.
- [ ] Close the window (Aegis stays in the tray). Plug in with nothing wrong. Expected: backs up quietly, the window does not open.

## 4. Tray icon (check on each OS)
- [ ] Look at the tray / menu bar icon while idle. Expected: plain icon; hover text says "Aegis: Last backup <when>" (or "never").
- [ ] During a backup. Expected: an arrow on the icon; hover text says "Backing up <name>...", with a percentage once known.
- [ ] Set a short reminder, wait past it (or use an old backup). Expected: orange dot; hover text says "<name>: last backup N days ago" (or "<name>: not backed up yet").
- [ ] Cause a problem (see section 8). Expected: red dot; hover text says "<name> needs you" (or "N backups need you").
- [ ] Open the tray menu. Expected: the plugged-in drive by name, its backups (back up one or all) and Eject.

## 5. Restore
- [ ] Click **Restore** on the card. Expected: When, What and Where side by side; the latest backup is picked and its times load by themselves.
- [ ] Pick a few files with the search box. Expected: the bottom bar says how many files and how big.
- [ ] Restore with the default place. Expected: a new **Restored <date>** folder on the Desktop with the files.
- [ ] Restore again to a folder that already has the same file names. Expected: nothing is overwritten; a new Restored folder is made.
- [ ] Choose **Everything**, start, then **Stop restore**. Expected: stops; files restored so far are kept.
- [ ] Restore while another backup runs (**[2nd stick]** or second backup on the same stick). Expected: both work.
- [ ] Without Aegis: open AEGIS-RESTORE on the stick and follow its README. Expected: the files come back (Windows: also check unzip works).

## 6. Per-backup options (three dots menu)
- [ ] **Folders...** with More options. Expected: change folders and files to skip; saved at once; the backup runs to include new folders.
- [ ] **Cleanup of old versions...**. Expected: settings saved at once.
- [ ] **Checks...**, **Check this backup thoroughly**. Expected: runs once now and reports a result.
- [ ] **Print passphrase sheet...**. Expected: the sheet opens; Print and Save as PDF work as in section 1.
- [ ] **Save recovery passphrase...**. Expected: four new words shown once; sheet titled "Recovery passphrase" prints/saves.
- [ ] Close Aegis, reopen, choose **Use recovery passphrase** on a locked backup (or enter it when asked). Expected: it opens the backup.
- [ ] **Change passphrase...**. Expected: a new suggested passphrase, its sheet offered when done; the new one works on the next backup.
- [ ] Change passphrase and unplug the stick during it. Expected: either the old or the new passphrase still opens the backup.
- [ ] **[2nd computer]** Change the passphrase on computer B, then back up on A. Expected: A asks for the passphrase once and remembers the new one.
- [ ] "Ask for my passphrase every time" on one backup. Expected: the other backups keep their remembered passphrase.

## 7. Settings (gear)
- [ ] Language: switch to Serbian, Spanish, Swedish. Expected: screens, tray menu, notifications and the passphrase sheet change; sheet also shows English text underneath.
- [ ] Start at login on. Log out and in. Expected: Aegis starts in the tray, window closed.
- [ ] Look: Light, Dark, follow computer. Expected: each applies at once; Dark follows the computer's setting.
- [ ] Updates choices (not the Store build). Expected: saved at once.
- [ ] Bottom of Settings. Expected: version, **Open log files** (opens the logs folder), **Source code**, **Support Aegis** (opens a web page), and the note that backups stay safe if Aegis is removed.
- [ ] **Report a problem...**. Expected: a short report with names, file and drive names taken out; **Report on GitHub** and **Email instead** open the browser / mail app only when clicked; **Save full log...** saves a file. Nothing is sent before a click. Check on each OS.

## 8. Problems and the window
- [ ] Plug in a read-only or full stick (or lock its switch). Expected: the window opens by itself once; card says in plain words what is wrong with a **How to fix** button.
- [ ] Rename a backed-up folder, back up. Expected: the card says folders not found with **Choose folders**; the rest is saved.
- [ ] Type a wrong passphrase where asked (or change it on another computer). Expected: **Try again** / **Use recovery passphrase** buttons.
- [ ] Window buried behind other windows, then a new problem. Expected: the taskbar button flashes (macOS: the dock icon bounces). Not in beta.4: expected to fail there.
- [ ] After a restart with the problem unsolved. Expected: the card still shows it; a second backup on the same drive going fine does not hide it.

## 9. Cleanup hold
- [ ] Back up, then delete or move most files in the folder, back up again. Expected: the card says old versions are kept safe until you check, with **Everything is fine** and **Restore files**.
- [ ] Back up again without choosing. Expected: backups keep running, nothing old is deleted.
- [ ] Click **Everything is fine**. Expected: the notice goes; normal cleanup resumes.

## 10. Drive with other backups, new computer, erase
- [ ] **[2nd stick]** Plug in a stick that holds a backup made on another computer. Expected: **This drive already has N backups**; nothing on the stick changes until you choose.
- [ ] Choose **Get files back**. Expected: it asks for that backup's passphrase, then the Restore page opens; no backup card is made and the stick is never written to.
- [ ] **[2nd computer]** Choose **Continue a backup here** with the passphrase. Expected: the backup appears; if this computer made it before, last backup time and folders are kept (missing folders left out); the first backup still checks files come back.
- [ ] Choose **Start a new backup** on such a stick. Expected: a separate backup with its own passphrase; the old ones untouched.
- [ ] **Not now**. Expected: asks again the next time you plug in.
- [ ] Mac only: join a different Wi-Fi network. Expected: backups are still shown as this computer's.
- [ ] Erase the stick, once in English and once in another language (Serbian Cyrillic: ОБРИШИ, Spanish: ELIMINAR, Swedish: RADERA). Expected: you must type the confirm word of the app's current language; ERASE is refused when the app is not in English. Secure wipe is offered on Linux only.
- [ ] **Forget on this computer** / **Delete from drive**. Expected: removes only the chosen backup; others stay.

## 11. Microsoft Store build (Windows only, separate install)
- [ ] Uninstall the MSI/NSIS build first; install **Aegis Backup** from the Store (or the MSIX).
- [ ] Open it. Expected: runs like the others; Settings has no update choices (the Store updates it).
- [ ] Start at login. Expected: after the first launch Aegis appears in Windows Settings, Apps, Startup as on; after signing out and in it starts in the tray without opening the window; Aegis Settings, Start at login turns it off and on.
- [ ] Turn Aegis off in Windows' own Startup list, then try the switch in Aegis. Expected: Aegis can't turn it back on and the switch says it couldn't change the setting.
- [ ] Remove Aegis. Expected: backups on the stick stay and can still be restored.

## 12. A non-technical tester
- [ ] Give them the installer and the stick, no help. Expected: they set up, back up and restore a file alone. Note every hesitation or question.
