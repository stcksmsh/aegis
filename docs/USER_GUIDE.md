# Aegis User Guide

Aegis backs up your folders to a USB drive. Backups are encrypted with a passphrase only you know. Plug the drive in → Aegis backs up. Lose your computer → plug the drive into a new one and get your files back.

## 1. Install

Go to the [latest release](https://github.com/stcksmsh/aegis/releases/latest) and download the file for your computer:

| Your computer | Download | Then |
|---|---|---|
| Windows | `Aegis_x.y.z_x64-setup.exe` | Double-click. If Windows says "Windows protected your PC": click **More info → Run anyway**. |
| Mac (Apple chip, 2020+) | `Aegis_x.y.z_aarch64.dmg` | Open, drag Aegis to Applications. First launch: see [below](#first-launch-warning). |
| Mac (Intel) | `Aegis_x.y.z_x64.dmg` | Same as above. |
| Linux (Ubuntu, Debian, Mint) | `Aegis_x.y.z_amd64.deb` | Double-click to install, or `sudo apt install ./Aegis_*.deb`. |
| Linux (any other) | `Aegis_x.y.z_amd64.AppImage` | Right-click → Properties → allow executing, then double-click. |

Not sure which Mac you have? Apple menu → **About This Mac**. "Chip: Apple M…" = Apple chip. "Processor: Intel" = Intel.

<!-- Restore at Microsoft Store launch: On Windows, Aegis is also in the Microsoft Store as **Aegis Backup**. Installed from the Store, it updates through the Store. -->

### First-launch warning

Aegis is free and isn't signed with a paid Apple or Microsoft certificate, so your computer warns you the first time. This happens once.

- **Windows** — "Windows protected your PC": click **More info**, then **Run anyway**.
- **Mac** — "Aegis can't be opened" / "Apple could not verify…":
  1. Click **Done** (not "Move to Trash").
  2. Open **System Settings → Privacy & Security**, scroll down, click **Open Anyway** next to Aegis, and confirm with your password.
  3. On older macOS (14 and earlier) you can instead right-click Aegis in Applications → **Open** → **Open**.

Nothing else to install. Aegis includes everything it needs.

**Mac:** the first time Aegis backs up, macOS asks whether Aegis may access your Documents, Desktop, or removable drives. Click **Allow**, or those folders can't be backed up. Changed your mind? System Settings → Privacy & Security → Files and Folders → Aegis.

## 2. First setup (about 2 minutes)

Setting up a backup takes four steps: **Drive**, **Folders**, **Passphrase**, **Done**. It starts by itself the first time you open Aegis; later, **Add backup** starts it again. **Back** returns to the step before, **Continue** goes on.

1. **Drive.** Plug in a USB drive and pick it. Each drive shows its size and, once your computer has opened it, how much space is free. Each drive also says whether it **Works on Windows, Mac and Linux** or is only readable on one of them; a disk inside your computer is marked **This computer's own drive** and is never picked for you. Don't see your drive? Unplug it and plug it back in. You can use a drive that already has files; Aegis stores backups in a hidden `.aegis` folder and does not touch your other files. Erasing the drive is optional: only if you want it wiped first, click **Erase a drive first…**, tick **Erase this drive** and type ERASE.
2. **Folders.** Tick the folders to protect: Documents, Pictures, Desktop, or click **Add folder** to choose your own. Each folder shows how big it is and how many files it holds (big folders say **Counting…** for a moment), and a bar shows how much of the drive's free space the ticked folders need. If they won't fit, Aegis names the biggest folder and **Continue** stays off until you untick a folder or go **Back** and choose a bigger drive. The first backup is usually a little smaller than the bar shows, because Aegis compresses your files. You can give the backup a name under **Name this backup** (optional).
3. **Passphrase.** Aegis suggests a passphrase of four random words, for example *maple orbit tundra violin*: easy to type, very hard to guess. Click **Suggest another** for different words, or **Use my own passphrase instead** to type one yourself.
   > ⚠️ Without the passphrase, nobody can open your backups — not even you. There is no reset.

   **Remember it on this computer** is ticked: backups then start by themselves when you plug in the drive. Untick it to type the passphrase every time for this backup (no automatic backups); your other backups keep their own choice. You can change this later in the backup's **⋯** menu. Click **Set up this drive**.
4. **Done.** Save your passphrase before you finish: click **Print…** to print the passphrase sheet or **Save as PDF…** to keep it as a file, or copy the words into a password manager. Keep it somewhere safe, never with the drive. Then tick **I have saved my passphrase** and click **Finish**. Meanwhile the first backup has already started; you can close the window, it keeps going. The first backup takes longest; later ones only copy what changed. How fast it goes depends mostly on the drive: a cheap USB stick writes about 10 MB per second (roughly 25 minutes for 15 GB), a USB SSD ten times faster.

   When the first backup is done, **Test restore** gets a few of your files back from the drive and compares them with the ones on your computer. **Your backup works** means they came back exactly right. If they didn't, Aegis says so and offers **Try again**; if it happens again, use a different drive.

   If you continued a backup that was already on the drive, there is nothing to save: step 4 says what happens next. Click **Run first backup now** (or **Not now**).

## 3. Everyday use

![Dashboard](images/dashboard.png)

- **Plug in your drive → backup starts automatically** (if Aegis remembers your passphrase and **Start Aegis when I log in** is on). Otherwise open Aegis and click **Back up now** on the backup's card.
- Each backup has its own card under **Your backups**. The card says how it is doing: **Up to date** with the time of the last backup, **Backing up** with how far along it is and about how long is left, how long ago it was backed up when its drive isn't plugged in (in orange once that is longer than your reminder), or **Didn't finish** with what went wrong and a button that fixes it (see [section 8](#8-when-something-goes-wrong)). A card whose drive is plugged in has **Back up now** and **Restore**.
- When a drive is plugged in, a strip at the top shows its name, how much space is free (in orange when less than a tenth is left) and **Eject drive**.
- The tray / menu bar icon shows the plugged-in drive (for example "DataTraveler 3.0 (57.8 GB)") with its backups: **Back up "name"** for each, **Back up all** when there are several, and **Eject** (ejects right away; a notification says when it's safe to unplug). Plus **Open Aegis** and **Quit Aegis**.
- The icon itself shows how your backups are doing, and pointing at it says it in words: the plain icon when all is well, an arrow while backing up ("Backing up Family photos…"), an orange dot when a backup is past its reminder ("Family photos: last backup 9 days ago"), a red dot when a backup needs you ("Family photos needs you"). On a Mac the dot is filled for "needs you" and hollow for "past its reminder".
- When Aegis starts by itself at login, or after you close its window, the window stays out of the way until a backup needs you: a wrong passphrase, old versions kept after many files changed, a drive that can't be written to or is full, or folders that can't be found. Then the window opens once for that problem. An unplugged drive or a stopped backup doesn't open it.
- At the top right: **Add backup**, the ◐ button, which switches the look (match your computer, light, or dark), and the gear, which opens **Settings**.
- Closing the window keeps Aegis running in the tray / menu bar so it can notice your drive. To stop it fully: tray icon → **Quit Aegis**.
- Wait until the backup is done, then click **Eject drive** before unplugging.
- The **⋯** button on a card has the options of that backup. Each change is saved as soon as you make it (**✓ Saved**), and most of them work while the drive isn't plugged in:
  - **Folders…** changes what is backed up (adding a folder starts a backup right away). **More options** in it: back up only files like these (for example `*.docx, *.pdf`), and files or folders to skip (for example `node_modules, *.tmp`). Folders that programs mark as temporary caches (with a file named `CACHEDIR.TAG`, as some programming tools do for the files they build) are left out by themselves; only the folder and that file are saved. Everything else in a project folder is kept, including hidden folders and files that Git is told to ignore. If you pick a marked folder itself for backup, it is backed up in full (and then no cache folder is left out of that backup).
  - **Cleanup of old versions…** removes older backups to save space, keeping one per day, week, month and year for as long as you choose (0 or empty = none of that kind), and can delete the oldest backups when the drive is almost full. The newest 3 backups are always kept.
  - **Reminders and automatic backups…**: back up when the drive is plugged in, remind you after this many days without a backup, back up again every so many hours while the drive stays plugged in (empty = off), and whether this computer remembers the passphrase or asks for it every time.
  - **Checks…**: a quick check after each backup, or a thorough one that reads back everything (much slower). **Check this backup thoroughly** runs the thorough check once, now; it needs the drive plugged in.
  - **Check that restore works** gets a few files back from the drive and compares them with yours (the card then says when restore last worked, or shows **Check failed** with **Check again**).
  - **Print passphrase sheet…** opens the sheet with the restore steps and a blank line to write the passphrase on (Aegis never prints a passphrase it has saved).
  - **Save recovery passphrase…** and **Change passphrase…** are explained in [section 6](#recovery-passphrase).
  - **Save drive details…** is explained in [section 5](#5-restoring-without-aegis), **Rename** changes the name Aegis shows for that backup (the drive itself isn't renamed), **Forget on this computer** is in [section 6](#6-moving-backups-to-another-computer), and **Delete from drive** in [section 4](#several-backups-on-one-drive).
- When an update is ready, a bar at the top offers **Install and restart**. Aegis never updates in the middle of a backup or restore.
- Unplugged mid-backup? No harm. Older backups stay intact; the next backup picks up again.
- Old versions are never deleted automatically after many files change at once. When a backup sees that many files changed or disappeared since the last one (more than 30% of them, and at least 200), for example after a virus scrambled them or a folder was deleted by mistake, its card says **Many files changed or disappeared since the last backup. Old versions are kept safe until you check.** Backups keep running, but no old version is cleaned up, not even when the drive is almost full (the backup then stops and says so). Check your files: if something is wrong, click **Restore files** and get them back from a backup made before the change ([section 4](#4-get-files-back)). If you changed or removed them on purpose, click **Everything is fine**, and cleanup works as before.

## 4. Get files back

Plug in the drive, open Aegis and click **Restore** on the backup's card. The Restore page has three columns, left to right:

1. **When**: the times this backup was made, newest first, grouped into Today, Yesterday, This week and Older. The latest is already picked. Click another one to go back further; **Show older** lists the rest.
2. **What**: **Everything**, or **Pick files** to get back only some of them (see below).
3. **Where**: a new folder on your Desktop called "Restored" followed by today's date. Click **Choose another folder** to put the files somewhere else.

The bar at the bottom says how many files that is and how big, then click **Restore everything** (or **Restore 15 files**, with the number you picked). When it is done, Aegis opens the folder.

Aegis never overwrites files that are already on your computer, even in a folder you chose. Changed your mind? Click **Stop restore**; the files restored so far stay in that folder.

Deleted a file, or removed a folder from Aegis? Older backups still have it, so you can get it back for up to a year. After that, Aegis cleans it off the drive (see **Options of each backup** in [section 7](#7-settings-explained)).

### Getting back just some files

If you only lost a few files or one folder, you don't need to restore everything:

1. Under **What**, choose **Pick files**. The backed-up folders appear.
2. Click the arrow next to a folder to look inside it.
3. Tick the files or folders you want back. Ticking a folder takes everything in it.
4. Looking for one file? Type part of its name in **Search in this backup**. The search looks through the folders you have opened.
5. Click **Restore** in the bar at the bottom.

Picking another time under **When** clears what you ticked.

### On a new or reinstalled computer

Install Aegis and plug in the drive. Aegis says **This drive already has N backups**: choose **Get files back** to only restore, or **Continue a backup here** to keep backing up on this computer, and type your **original passphrase**. Aegis finds the backup that this passphrase opens. See [section 6](#6-moving-backups-to-another-computer) for both.

### Several backups on one drive

One drive can hold separate backups, for example one per company. Each has its own passphrase, and each passphrase opens only its own backup.

To add another one, choose **Add backup** on a drive that already has backups and type a **new** passphrase. Aegis asks before it creates a separate backup, so a mistyped passphrase never starts a new one by accident. Each backup needs its own passphrase: typing the passphrase of a backup you already have adds the folders you chose to that backup (Aegis tells you), it doesn't make a new one. Each backup gets its own card under **Your backups**; **Restore** on a card opens the Restore page for that backup.

Backups on the same drive run one after another (a card says **Waiting** until its turn, and **Back up now** on that drive's other cards is greyed out until then): a USB drive isn't faster with two at once. You can restore from one backup while another one is backing up.

No longer need one of them? Plug in the drive, click **⋯** on its card, and choose **Delete from drive**, then type its name. That backup and all its saved versions are deleted from the drive; the other backups stay. Erasing the whole drive also removes all its backups from Aegis.

## 5. Restoring without Aegis

After each backup, Aegis keeps a folder called **AEGIS-RESTORE** on the drive up to date. It lets you get your files back on any Windows, Mac or Linux computer, even one without Aegis:

1. Open **AEGIS-RESTORE** on the drive and read **README.txt** (English). If Aegis is set to Serbian, the same steps are also in **PROCITAJ.txt**.
2. Double-click **restore-windows.bat** (Windows) or **restore-mac.command** (Mac). On Linux, run `bash restore-linux.sh`.
3. Type your passphrase and press Enter twice.

Your files go into a new folder on the Desktop called "Aegis restore" followed by the date. Nothing on the computer is overwritten.

**Save drive details…** in a card's **⋯** menu also saves a short note about where your backup is on the drive, to keep with your papers. It contains no passphrase.

Aegis stores backups in the open [restic](https://restic.net) format, so a technical helper can also restore them with your passphrase.

## 6. Moving backups to another computer

A backup belongs to the data, not to a computer. To let another computer take over (for example, you set it up on your laptop and the office PC should continue):

1. On the new computer: install Aegis and plug in the drive. If this computer doesn't back up to the drive yet, Aegis says **This drive already has N backups**, made on another computer; nothing on the drive changes until you choose. Choose **Continue a backup here** and type the backup's passphrase. If that backup is one this computer already uses, its folders stay as they are. If this computer made that backup before (for example, after Aegis's settings were reset), Aegis keeps when it last backed up and the folders it was backing up, leaving out any folder that is no longer on this computer. (**Start a new backup** instead sets up a separate backup on the drive with its own passphrase. **Not now** asks again the next time you plug in the drive; you can also choose **Add backup**, pick the drive and type the passphrase.)
2. Aegis finds the existing backup and shows which folders the other computer backed up. If the files live in different folders on this computer, click **⋯** on its card under **Your backups** and choose **Folders…**.
3. Earlier backups stay on the drive and can still be restored. On the Restore page, each backup shows which computer made it. Cleaning up old backups on one computer never deletes the other computer's backups.
4. On the old computer: click **⋯** on the backup's card under **Your backups** and choose **Forget on this computer**. Aegis stops backing up there and forgets the saved passphrase; the backups on the drive are kept. Delete any copies of the files that should not stay on the old computer. **Forget** also works for a drive that is lost or broken: the drive doesn't need to be plugged in.

### Just getting files back

Only need some files from another computer's backup (for example, after that computer broke)? Plug in the drive and choose **Get files back** on the **This drive already has N backups** screen. Type the backup's passphrase and Aegis opens the Restore page for that backup; restore as in section 4, always into a new folder. A wrong passphrase asks again. Nothing on the drive changes, the backup doesn't get a card under **Your backups**, and this computer never backs up into it. The **⋯** next to **Restore files** has **Check that restore works**, **Print passphrase sheet…** and **Forget on this computer** (closes it now). Aegis forgets that backup when you unplug the drive and doesn't keep its passphrase; to get more files later, plug in the drive, choose **Get files back** again and type the passphrase.

### Passphrase sheet

The last step of setting up a new backup shows the passphrase sheet: the backup's name, the passphrase in large letters, the drive, numbered steps for getting your files back, and a QR code that leads to the Aegis help and download page, in the language Aegis is set to. If that isn't English, each heading, the warning and each step also have the English text under them, so whoever finds the sheet can read it. Click **Print…** to print it, or **Save as PDF…** to save it as a file: Aegis suggests your Documents folder and a file name, and says where it saved it. Keep the paper or the file in a safe place, never together with the drive.

### Recovery passphrase

A recovery passphrase is a second passphrase that also opens a backup, in case the everyday one is ever lost. With the drive plugged in, click **⋯** on the backup's card and choose **Save recovery passphrase…**. If this computer doesn't remember the passphrase, type it first. Aegis shows four words once: click **Print passphrase sheet…** to print them or save them as a PDF, or write them down, and keep them somewhere safe, away from the drive. Aegis doesn't keep them. Making a new recovery passphrase on the same computer stops the earlier recovery sheet from working.

### Changing your passphrase

With the drive plugged in, click **⋯** on the backup's card and choose **Change passphrase…**. Type the current passphrase (if this computer remembers it, you only confirm instead). Aegis suggests a new one; you can type your own, the same way as when setting up. Then print or save the new passphrase sheet. A recovery passphrase made on this computer keeps working. If you typed a recovery passphrase from another computer as the current one, that one stops working. Other computers that remembered the old passphrase ask for the new one once, the next time the drive is plugged in, and then remember the new one. Unplugging the drive in the middle of a change does no harm: the new passphrase is added before the old one stops working, so the old or the new one always opens the backup.

## 7. Settings explained

The gear at the top right opens **Settings**. It holds only what is the same for the whole computer. Each change is saved as soon as you make it; **✓ Saved** next to the title confirms it.

**This computer**

| Setting | Meaning |
|---|---|
| Language | English, Serbian Cyrillic (Српски), Serbian Latin (Srpski) or Swedish (Svenska). More languages appear as volunteers finish translating them. "Same as this computer" follows your computer's language. Changes right away. Missing your language? Anyone can [help translate Aegis](https://hosted.weblate.org/engage/aegis/) in a web browser. If you picked a language you can't read, it's the first box under **Settings**, labelled "(Language)". |
| Start Aegis when I log in | Aegis starts in the tray / menu bar when you log in, so it notices your drive. Needed for backups that start when you plug in the drive. |
| Look | Light, Dark, or System (follows your computer). The same as the ◐ button at the top right. |

**Updates**

| Setting | Meaning |
|---|---|
| Fixes install by themselves (recommended) | Aegis installs fixes for the version you have, and newer versions that fix a security problem. |
| Also install new features | Aegis also installs new versions with new features. |
| Don't update by itself | Aegis never installs updates by itself. |
| Try new versions early | A switch, normally off. On, Aegis also installs versions that are still being tried out (betas), before everyone else gets them. They are less tested, so keep another copy of anything important. With "Don't update by itself" chosen, the switch can't be changed and does nothing. |

If you installed a beta version of Aegis yourself, **Try new versions early** starts on. You can turn it off at any time. That never takes you back to an older version: you keep the one you have until a newer finished version comes out.

Aegis never installs an update while a backup or restore is running. <!-- Restore at Microsoft Store launch: If you installed Aegis from the Microsoft Store, the Store updates it, so **Settings** has no **Updates** choices. -->

At the bottom: the version of Aegis you have, **Having problems? Open log files** (opens the folder with Aegis's logs, to attach when you ask for help), **Report a problem…** (see [section 8](#report-a-problem)), and **Source code**, which opens the page where anyone can read how Aegis works (Aegis is free and open source). **Support Aegis**, next to "free and open source", opens a page where you can give to its development if you like; Aegis never asks anywhere else.

**Options of each backup**

What to back up, which files to skip, cleaning up old backups, reminders and whether the passphrase is remembered belong to each backup, so two backups can work differently. They are in that backup's menu: click **⋯** on its card (see [section 3](#3-everyday-use)). When you update from an older Aegis, every backup starts with the settings you had.

## 8. When something goes wrong

When a backup doesn't finish, its card says **Didn't finish**, what went wrong in plain words, and a button that fixes it. A problem stays on its own backup's card, also after Aegis restarts, until that backup runs again: a second backup on the same drive that goes fine doesn't hide it.

| The card says | The button |
|---|---|
| The drive can't be written to | **How to fix** shows the steps for your computer: slide the drive's small lock switch (if it has one) to unlocked, unplug the drive and plug it back in, then **Try again**. |
| Wrong passphrase | **Try again** asks for the passphrase again (passphrases are case-sensitive: check Caps Lock). Lost it? **Use recovery passphrase** asks for the one on your recovery sheet instead. |
| The drive is full | **Choose what to keep** opens **Cleanup of old versions**, to keep fewer old versions. **Free up space** opens the drive, to delete files you don't need from it (leave the Aegis folders alone). |
| The drive was unplugged during the backup | Plug it in, then **Back up now**. Older backups are not harmed. |
| None of the folders were found | **Choose folders** opens the backup's folders, to pick the ones that moved. |
| Aegis is missing part of itself | **Reinstall Aegis** opens the download page. Install it again over the old one; your backups and settings stay. |
| The restore check failed | **Check again** runs the check again. If it keeps failing, try another drive. |
| Anything else | **Try again**. If it keeps failing, click **Report this problem** under it (see [Report a problem](#report-a-problem)). |

A backup that runs too long can be stopped with **Stop** on its card. Stopping is not a problem: the card goes back to how it was, with a short **Backup stopped** note, and your earlier backups stay as they were. **Stop** asks the backup to stop; if it is already finishing, it completes normally instead. A backup that is already cleaning up old versions or checking itself can't be stopped: it ends in a few minutes. The card says **Up to date** only while the last backup is recent (younger than your reminder, or a week if reminders are off); after that it says how long ago it was.

| Problem | Fix |
|---|---|
| Drive not detected | Unplug and re-plug. Make sure the drive shows up in your file manager. |
| "Saved, but some files were skipped" | Some files were open or couldn't be read. Everything else was saved. Close other apps and back up again. |
| "Saved, but these folders weren't found" | A folder Aegis backs up was moved, renamed or deleted. Everything else was saved. Click **⋯** on its card under **Your backups** and choose **Folders…**. |
| Can't erase drive | Unplug it, plug it back in, and try again. Still failing? Erase it as **exFAT** with Disk Management (Windows) or Disk Utility (Mac), then try again. |
| "Your backup drive is almost full" | Less than 10% free space is left on the drive (with **When the drive is almost full, delete the oldest backups** on, under **Cleanup of old versions…**, Aegis already deleted what it could). Plug in a bigger drive, free up space on it, or keep fewer old backups (the backup's **⋯** menu → **Cleanup of old versions…**). |
| "<folder> has far fewer files than at the last backup" | Many files disappeared from that folder since the last backup (more than 30% of them, and at least 50). The backup still ran. If you deleted them on purpose, nothing to do. If not, get them back from an earlier backup: see [section 4](#4-get-files-back). |
| Something else | Tell us: see [Report a problem](#report-a-problem) below. |

### Report a problem

**Settings** → **Report a problem…** (or **Report this problem** on a backup's card) opens a short report: your Aegis version, your computer's system, the kind of drive, and the latest lines of Aegis's log file. Names of people and computers, file and folder names, drive and backup names, and email addresses are taken out first, and the report never contains your passphrase. Nothing is sent until you click one of the buttons.

1. Write what happened at the top of the text. You can change or delete anything in it.
2. Click **Report on GitHub**: your web browser opens a new report on Aegis's GitHub page with your text filled in. You need a free GitHub account to send it. If your text is too long for that, Aegis says so: use **Save full log…** and attach the file instead.
3. No GitHub account? **Email instead** opens your mail app with the report, to **support.aegis@kostavukicevic.com**. If no email opens, write to that address and paste the report.
4. If you can, click **Save full log…**, save the file, and attach it to your report or email: it has the whole log of today and yesterday, with the same names taken out.

The log files themselves are in: Windows `%LOCALAPPDATA%\aegis\Aegis\data\logs`, Mac `~/Library/Application Support/com.aegis.Aegis/logs`, Linux `~/.local/share/aegis/logs` (**Settings** → **Open log files**). Logs never contain your passphrase.

## 9. Removing Aegis

Your backups on the drive stay safe if you remove Aegis; any computer with Aegis can restore them. Removing Aegis never changes the drive. Keep your passphrase: you need it to get files back on any computer.

- **Windows**: Settings → Apps → Installed apps → **Aegis** → **Uninstall**.
- **Mac**: quit Aegis (menu bar icon → **Quit Aegis**), then drag Aegis from Applications to the Trash.
- **Linux**: remove Aegis in your software center, or delete the AppImage file if you used that.

Aegis keeps its own settings (your backups, their folders and options) and its logs on this computer. Removing Aegis can leave them behind, so installing it again picks up where you left off. To remove them as well, delete these folders:

| Your computer | Folders |
|---|---|
| Windows | `%APPDATA%\aegis`, `%LOCALAPPDATA%\aegis`, `%APPDATA%\io.github.stcksmsh.aegis` and `%LOCALAPPDATA%\io.github.stcksmsh.aegis` |
| Mac | `~/Library/Application Support/com.aegis.Aegis` and `~/Library/Application Support/io.github.stcksmsh.aegis` |
| Linux | `~/.config/aegis`, `~/.local/share/aegis`, `~/.config/io.github.stcksmsh.aegis` and `~/.local/share/io.github.stcksmsh.aegis` |

Passphrases Aegis remembers are in your computer's password store, under the name "Aegis": Credential Manager on Windows, Keychain Access on a Mac, Passwords and Keys on Linux. Delete those entries there if you like.
