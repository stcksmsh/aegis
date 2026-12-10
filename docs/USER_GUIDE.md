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

   **Remember it on this computer** is ticked: backups then start by themselves when you plug in the drive. Untick it to type the passphrase every time (no automatic backups). You can change this later in **Settings**. Click **Set up this drive**.
4. **Done.** Save your passphrase before you finish: click **Print…** to print the passphrase sheet or **Save as PDF…** to keep it as a file, or copy the words into a password manager. Keep it somewhere safe, never with the drive. Then tick **I have saved my passphrase** and click **Finish**. Meanwhile the first backup has already started; you can close the window, it keeps going. The first backup takes longest; later ones only copy what changed. How fast it goes depends mostly on the drive: a cheap USB stick writes about 10 MB per second (roughly 25 minutes for 15 GB), a USB SSD ten times faster.

   When the first backup is done, **Test restore** gets a few of your files back from the drive and compares them with the ones on your computer. **Your backup works** means they came back exactly right. If they didn't, Aegis says so and offers **Try again**; if it happens again, use a different drive.

   If you continued a backup that was already on the drive, there is nothing to save: step 4 says what happens next. Click **Run first backup now** (or **Not now**).

## 3. Everyday use

![Dashboard](images/dashboard.png)

- **Plug in your drive → backup starts automatically** (if Aegis remembers your passphrase and **Start Aegis when I log in** is on). Otherwise open Aegis and click **Back up now** on the backup's card.
- Each backup has its own card under **Your backups**. The card says how it is doing: **Up to date** with the time of the last backup, **Backing up** with how far along it is and about how long is left, how long ago it was backed up when its drive isn't plugged in (in orange once that is longer than your reminder), or **Didn't finish** with what went wrong and a button to try again. A card whose drive is plugged in has **Back up now** and **Restore**.
- When a drive is plugged in, a strip at the top shows its name, how much space is free (in orange when less than a tenth is left) and **Eject drive**.
- The tray / menu bar icon shows the plugged-in drive (for example "DataTraveler 3.0 (57.8 GB)") with its backups: **Back up "name"** for each, **Back up all** when there are several, and **Eject** (ejects right away; a notification says when it's safe to unplug). Plus **Open Aegis** and **Quit Aegis**.
- At the top right: **Add backup**, the ◐ button, which switches the look (match your computer, light, or dark), and the gear, which opens **Settings**.
- Closing the window keeps Aegis running in the tray / menu bar so it can notice your drive. To stop it fully: tray icon → **Quit Aegis**.
- Wait until the backup is done, then click **Eject drive** before unplugging.
- The **⋯** button on a card has more: **Folders…** changes what is backed up (adding a folder starts a backup right away), **Rename** changes the name Aegis shows for that backup (the drive itself isn't renamed), **Check that restore works** gets a few files back from the drive and compares them with yours (the card then says when restore last worked, or shows **Check failed** with **Try again**), **Save drive details** is explained in [section 5](#5-restoring-without-aegis), **Forget on this computer** in [section 6](#6-moving-backups-to-another-computer), **Delete from drive** in [section 4](#several-backups-on-one-drive).
- When an update is ready, a bar at the top offers **Install and restart**. Aegis never updates in the middle of a backup or restore.
- Unplugged mid-backup? No harm. Older backups stay intact; the next backup picks up again.

## 4. Get files back

Plug in the drive, open Aegis and click **Restore** on the backup's card. The Restore page has three columns, left to right:

1. **When**: the times this backup was made, newest first, grouped into Today, Yesterday, This week and Older. The latest is already picked. Click another one to go back further; **Show older** lists the rest.
2. **What**: **Everything**, or **Pick files** to get back only some of them (see below).
3. **Where**: a new folder on your Desktop called "Restored" followed by today's date. Click **Choose another folder** to put the files somewhere else.

The bar at the bottom says how many files that is and how big, then click **Restore everything** (or **Restore 15 files**, with the number you picked). When it is done, Aegis opens the folder.

Aegis never overwrites files that are already on your computer, even in a folder you chose. Changed your mind? Click **Stop restore**; the files restored so far stay in that folder.

Deleted a file, or removed a folder from Aegis? Older backups still have it, so you can get it back for up to a year. After that, Aegis cleans it off the drive (see **Clean up old backups** in [section 7](#7-settings-explained)).

### Getting back just some files

If you only lost a few files or one folder, you don't need to restore everything:

1. Under **What**, choose **Pick files**. The backed-up folders appear.
2. Click the arrow next to a folder to look inside it.
3. Tick the files or folders you want back. Ticking a folder takes everything in it.
4. Looking for one file? Type part of its name in **Search in this backup**. The search looks through the folders you have opened.
5. Click **Restore** in the bar at the bottom.

Picking another time under **When** clears what you ticked.

### On a new or reinstalled computer

Install Aegis, plug in the drive, choose **Add backup**, pick the drive and type your **original passphrase**. Aegis finds the backup that this passphrase opens. Then use **Restore**.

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

**Save drive details** in a card's **⋯** menu (or under **Advanced**) also saves a short note about where your backup is on the drive, to keep with your papers. It contains no passphrase.

Aegis stores backups in the open [restic](https://restic.net) format, so a technical helper can also restore them with your passphrase.

## 6. Moving backups to another computer

A backup belongs to the data, not to a computer. To let another computer take over (for example, you set it up on your laptop and the office PC should continue):

1. On the new computer: install Aegis and plug in the drive. If this computer doesn't back up to the drive yet, Aegis says **This drive already has N backups**, made on another computer; nothing on the drive changes until you choose. Choose **Continue a backup here** and type the backup's passphrase. If that backup is one this computer already uses, its folders stay as they are. (**Start a new backup** instead sets up a separate backup on the drive with its own passphrase. **Not now** asks again the next time you plug in the drive; you can also choose **Add backup**, pick the drive and type the passphrase.)
2. Aegis finds the existing backup and shows which folders the other computer backed up. If the files live in different folders on this computer, click **⋯** on its card under **Your backups** and choose **Folders…**.
3. Earlier backups stay on the drive and can still be restored. On the Restore page, each backup shows which computer made it. Cleaning up old backups on one computer never deletes the other computer's backups.
4. On the old computer: click **⋯** on the backup's card under **Your backups** and choose **Forget on this computer**. Aegis stops backing up there and forgets the saved passphrase; the backups on the drive are kept. Delete any copies of the files that should not stay on the old computer. **Forget** also works for a drive that is lost or broken: the drive doesn't need to be plugged in.

### Just getting files back

Only need some files from another computer's backup (for example, after that computer broke)? Plug in the drive and choose **Get files back** on the **This drive already has N backups** screen. Type the backup's passphrase and Aegis opens the Restore page for that backup; restore as in section 4, always into a new folder. A wrong passphrase asks again. Nothing on the drive changes, the backup doesn't get a card under **Your backups**, and this computer never backs up into it. Aegis forgets that backup when you unplug the drive and doesn't keep its passphrase; to get more files later, plug in the drive, choose **Get files back** again and type the passphrase.

### Passphrase sheet

The last step of setting up a new backup shows the passphrase sheet: the backup's name, the passphrase, the drive and how to get your files back, in the language Aegis is set to. Click **Print…** to print it, or **Save as PDF…** to save it as a file: Aegis suggests your Documents folder and a file name, and says where it saved it. Keep the paper or the file in a safe place, never together with the drive.

## 7. Settings explained

The gear at the top right opens **Settings**; **Advanced** opens from the button at the bottom of Settings. Each page has its own Save button and saves only what is on that page.

**Settings**

| Setting | Meaning |
|---|---|
| Language | English, Serbian Cyrillic (Српски), Serbian Latin (Srpski) or Swedish (Svenska). More languages appear as volunteers finish translating them. "Same as this computer" follows your computer's language. Changes right away. Missing your language? Anyone can [help translate Aegis](https://hosted.weblate.org/engage/aegis/) in a web browser. If you picked a language you can't read, it's the first box under **Settings**, labelled "(Language)". |
| Skip these files or folders | Files to skip, e.g. `*.tmp` or `node_modules`. Aegis already skips temporary files and Windows/Mac system clutter. |
| Quickly check each backup after it's made | After each backup, quickly checks that it can be read. Recommended. |
| Delete the oldest backups when the drive is full | On by default. Before each backup, if less than 10% of the drive is free, Aegis deletes this computer's oldest backups one at a time until there is room again. The 3 newest backups are always kept. A message tells you the date of the oldest backup that is left. |
| Back up automatically when your Aegis drive is plugged in | Automatic backups on plug-in. Needs "Remember my passphrase on this computer". |
| Start Aegis when I log in | Aegis starts in the tray / menu bar when you log in, so it notices your drive. Needed for automatic backups. Takes effect right away. |
| Your passphrase: Remember my passphrase on this computer | Keeps the passphrase in your computer's secure storage so backups run without asking. |
| Your passphrase: Ask for my passphrase every time | Never keeps the passphrase; you type it every time. No automatic backups. |
| Remind me to back up after this many days | If your drive hasn't been backed up for this many days, Aegis reminds you. 0 = never. |
| Back up again every this many hours | If you leave the drive plugged in, Aegis backs up again every N hours. 0 = only when plugged in. |

**Advanced**

| Setting | Meaning |
|---|---|
| Check backups thoroughly | Reads back all backup data after each backup. Much slower; catches failing drives. |
| Only back up files like these | Leave empty to back up everything in your folders. Example: `*.docx, *.pdf`. |
| Clean up old backups | How many old backups to keep (newest, daily, weekly, monthly, yearly). On from the start: Aegis keeps a backup from each of the last 7 days, 4 weeks and 12 months, plus the 3 newest, and deletes older ones so the drive doesn't fill up. Untick **Automatically delete old backups based on these settings** to keep everything (the drive then fills up over time). |
| Save drive details | Saves a short note about where your backup is on the drive. No passphrase in it. |
| Open log files | Opens the folder with Aegis's logs, for when you ask for help. |

## 8. Problems?

| Problem | Fix |
|---|---|
| Drive not detected | Unplug and re-plug. Make sure the drive shows up in your file manager. |
| "Wrong passphrase" | Passphrases are case-sensitive. Check Caps Lock. |
| "Saved, but some files were skipped" | Some files were open or couldn't be read. Everything else was saved. Close other apps and back up again. |
| "Saved, but these folders weren't found" | A folder Aegis backs up was moved, renamed or deleted. Everything else was saved. Click **⋯** on its card under **Your backups** and choose **Folders…**. |
| Can't erase drive | Unplug it, plug it back in, and try again. Still failing? Erase it as **exFAT** with Disk Management (Windows) or Disk Utility (Mac), then try again. |
| "Your backup drive is almost full" | Less than 10% free space is left on the drive (with **Delete the oldest backups when the drive is full** on, Aegis already deleted what it could). Plug in a bigger drive, free up space on it, or keep fewer old backups in **Advanced → Clean up old backups** (make sure **Automatically delete old backups** is ticked). |
| "<folder> has far fewer files than at the last backup" | Many files disappeared from that folder since the last backup (more than 30% of them, and at least 50). The backup still ran. If you deleted them on purpose, nothing to do. If not, get them back from an earlier backup: see [section 4](#4-get-files-back). |
| Something else | Open an [issue](https://github.com/stcksmsh/aegis/issues) and attach the logs: **Advanced → Open log files**. They are in: Windows `%LOCALAPPDATA%\aegis\Aegis\data\logs`, Mac `~/Library/Application Support/com.aegis.Aegis/logs`, Linux `~/.local/share/aegis/logs`. Logs never contain your passphrase. |
