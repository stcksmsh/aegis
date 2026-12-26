# Aegis IPC API (Local)

Base address:
```
http://127.0.0.1:7878
```

Notes:
- Local-only; no auth layer yet.
- Passphrases are accepted only in-memory per request.
- Sensitive paths are not returned by default.

## Preflight
`GET /v1/preflight`

Reports what this computer can do, so the UI can gate actions without knowing about
platform-specific tools. All fields are plain capability flags, not tool names.

Response fields:
- `restic`: boolean — restic binary is available
- `can_list`: boolean — the agent can list removable drives
- `can_mount`: boolean — the agent can mount a drive
- `can_format`: boolean — the agent can format a drive as exFAT
- `can_wipe`: boolean — the agent can securely wipe a drive (Linux only for now)
- `platform`: `"linux" | "macos" | "windows"`

## Devices
`GET /v1/devices`

Lists the drives offered for setup: `{"devices": [...]}`. Each device has:
- `path`, `name`, `size`: the disk (on macOS and Windows `path` is the mount path)
- `model`: string or `null`
- `removable`: boolean
- `internal`: boolean — the disk sits inside the computer (SATA, NVMe, SAS, SCSI, RAID, ATA).
  Windows only, where internal second disks are offered too; `false` on Linux and macOS and
  whenever Windows can't tell
- `partitions`: list of `path`, `name`, `size`, `fstype` (string or `null`), `mountpoints`,
  `free_bytes` and `total_bytes` (bytes free and in all on the opened partition; `null` when it
  isn't opened)

Example partition:
`{"path": "/dev/sdb1", "name": "sdb1", "size": "57.3G", "fstype": "exfat", "mountpoints": ["/media/ana/SANDISK"], "free_bytes": 55834574848, "total_bytes": 61530439680}`

## Folder Size
`POST /v1/folders/size`

Size and file count of a folder the user may back up, for the setup screen.
Request: `{"path": "~/Pictures"}` (`~/` for the home folder, or an absolute path).

Response: `{"bytes": 40909563904, "files": 12400, "complete": true}`. Only regular files count;
symlinks are not followed and unreadable entries are skipped. Measuring stops after 10 seconds:
`complete` is then `false` and the folder holds at least that much.

Errors: `400` when the path isn't an absolute folder or can't be read.

## Status
`GET /v1/status`

Response fields:
- `first_run`: boolean
- `drive`: connected/trusted status + mount path; when connected and trusted also includes
  `free_bytes` and `total_bytes` (bytes free/total on that drive's mount, if known).
  `instance_ids` lists the backups on the connected drive that this computer uses; `drive_id`
  is the first of them (or the drive's own id when none is set up here).
  `unknown_backups` counts the backups on the connected drive that this computer doesn't use
  (made on another computer); 0 when no drive is connected, its format is newer than this
  version reads, or this computer already backs up to the drive (those backups stay reachable
  through `POST /v1/drives/setup`). Counted when the drive is plugged in and after `POST /v1/drives/setup`. The UI
  shows the "This drive already has N backups" screen when it is above 0. Example:
  `"drive": {"connected": true, "trusted": false, "drive_id": "d-1f2e", "instance_ids": [], "mount_path": "/media/ana/SANDISK", "unknown_backups": 2, ...}`
- `last_run`: last run summary; `drive_id` is the config key of the backup it belongs to (null if unknown or in older saved state); `drive_almost_full` is true if the drive had under 10% free
  space after this run. `code` (absent when nothing went wrong) says what went wrong, for the
  UI to pick the button that fixes it; `message` already says it in the UI's language. Codes:
  `unplugged`, `wrong_passphrase`, `folders_not_found` (none of the folders found),
  `drive_read_only` (the drive can't be written to), `drive_full`, `held_drive_full` (almost
  full while held, see `cleanup_hold`), `engine_missing` (Aegis's backup program is missing),
  `check_failed` (saved, but reading it back failed), `files_skipped` (saved, some folders or
  files not found), `cleanup_failed` (saved, old versions not cleaned up), `failed` (anything
  else). Clients must treat an unknown code as `failed`. The run's error text from the system
  stays in the log; it never reaches the API.
- `last_runs`: each backup's own last run, `{"<drive_id>": <run as in last_run>}`. A run in
  progress has `finished_epoch` null. A later run of one backup never replaces another's, so a
  backup's problem stays until that backup runs again. Finished runs are saved in the config
  (top-level `last_runs`) and survive a restart; a run in progress is not saved.
- `stopped_drive_ids`: backups the user stopped with Cancel Backup since their last run (not
  saved: gone after a restart)
- `running`: boolean
- `restore_test_drive_ids`: backups whose restore check runs right now (see Test Restore)
- `thorough_check_drive_ids`: backups being checked thoroughly right now (see Check Thoroughly)
- `trusted_drives[].restore_test`: result of that backup's last restore check,
  `{"epoch": 1796720400, "ok": true}`, or absent if it was never checked. `ok` is false when a
  file came back different from the original. Saved in the config, so it survives a restart.
- `trusted_drives[].options`: that backup's own options (see Update Backup), e.g.
  `{"include_patterns": [], "exclude_patterns": ["node_modules"], "retention": {"enabled": false, "keep_last": 0, "keep_daily": 0, "keep_weekly": 0, "keep_monthly": 0, "keep_yearly": 0, "min_snapshots": 3}, "quick_verify": true, "deep_verify": false, "delete_oldest_when_full": true, "auto_backup_on_insert": true, "remember_passphrase": true, "reminder_days": 7, "backup_interval_hours": 0}`
  Two more fields are set by backups, not by Update Backup:
  - `cleanup_hold`: present and `true` while the backup is held after a mass change. A finished
    backup sets it when, compared with this backup's previous run on this computer, more than 30%
    of the files (and at least 200) changed, or the file count dropped by more than 30% (and at
    least 200). While held, no old backup is deleted: cleanup (`retention`) is skipped, starting
    with the run that set it, and instead of making room on an almost full drive
    (`delete_oldest_when_full`) the backup stops with `last_run.status` `"Failed"` and the message
    `kept_old_versions_drive_full`. Backups still run and add new versions. Cleared only by
    Confirm Changes.
  - `last_file_count`: files in this backup's last finished run; absent before its first run in
    1.1. Never set by a cancelled or failed run, or one with a folder not found (that run never
    sets the hold either).
- `restic_available`: boolean
- `config`: the app-wide settings: `backup_sources` (folders offered for a new backup),
  `paranoid_mode`, `update_policy` (`"security" | "all" | "off"`), `beta_updates` (boolean) and
  `language` (`null` = the computer's language)

Note: every `drive_id` in requests is a backup id ("instance", see COMPATIBILITY.md). For drives
set up before 1.0 it equals the drive's own id.

## Update Config
`POST /v1/config`

Request:
```
{
  "backup_sources": [{"label": "Documents", "path": "~/Documents"}],
  "paranoid_mode": false,
  "update_policy": "security",
  "beta_updates": false,
  "language": "sr"
}
```

Every field is optional: only the fields sent are changed. Responds with the status. The options
of each backup (folders to skip, cleanup, reminders, remembering the passphrase, …) are not here:
see Update Backup.

`paranoid_mode` (never remember any passphrase): while true, every backup's
`remember_passphrase` is false and turning it on deletes every saved passphrase.
`update_policy`: `"security"` (default) installs fixes for this version and newer versions marked
as security fixes, `"all"` every update within the major version, `"off"` none. Read by the app,
which never installs during a backup or restore.
`beta_updates`: also get beta versions: within the major version they install by themselves, one of
a newer major version is only offered. `update_policy` `"off"` still means none. Until it is set
it is false, except that a beta version of Aegis turns it on and saves that when it starts.
`language`: a code from `languages` in `GET /v1/i18n` (`"en"`, `"sr"` (Cyrillic), `"sr-Latn"`,
`"sv"`, …) or `"system"` (anything else also means the computer's language). Applies right away to notifications, tray, messages and `GET /v1/i18n`.

## Texts
`GET /v1/i18n`

Every user-facing text in the current language, English where a translation is missing, and
the languages the user can pick (each named in itself, English first):
`{"lang": "sr", "strings": {"back_up_now": "Направи копију сада", "days_ago_few": "…", …},
"languages": [{"code": "en", "name": "English"}, {"code": "sr", "name": "Српски (ћирилица)"}, …]}`.
Keys come from `locales/*.json` (see docs/TRANSLATING.md); plural forms end in `_one`, `_few`,
`_other`; `{{name}}` marks a value filled in by the app. A language is listed once about 95% of
its texts are translated; `POST /v1/config` accepts only a listed code or `"system"`.

## Setup Drive
`POST /v1/drives/setup`

Request:
```
{
  "mount_path": "/media/user/USB",
  "label": "Aegis Backup",
  "passphrase": "...",
  "remember_passphrase": false,
  "paranoid_mode": false,
  "new_instance": false,
  "restore_only": false
}
```

The passphrase is tried against every backup on the drive. If one opens, this computer uses it.
If the drive has backups but none opens, the response is `409` unless `new_instance` is true
(then a separate backup is created). If the passphrase opens a backup this computer already
uses, the two join: it keeps its name and the given folders are added to its own (`joined: true`).
An existing backup this computer doesn't know yet (e.g. after its settings were reset) starts with
the time of this computer's newest backup in it as its last backup (none if it has none). A backup
dated in the future (wrong clock or a crafted drive) is skipped. Set up without `backup_sources`, it
keeps the folders of that same backup that exist here; with none left, or no backup from this
computer, the default folders. On Windows only plain drive-letter folder paths count: `\\?\` paths
and network shares from the drive are left out.

`remember_passphrase` is the new backup's own choice (stored in its `options`); every other option
starts at its default, or keeps its value when this computer already used the backup.
`paranoid_mode` sets the app-wide setting (see Update Config).

`restore_only: true` ("Get files back") opens the backup the passphrase opens for restoring only.
Nothing is written to the drive (no drive marker is created; `409` if none opens) and the
app-wide `paranoid_mode` setting is left as it is. The backup is kept in this
computer's memory only, apart from its own backups (never saved; forgotten when the drive is
unplugged or the agent restarts): `/snapshots`, `/snapshots/stats`,
`/snapshots/browse` and `/restore` accept its `drive_id` while the drive is plugged in, but it never
appears in `trusted_drives`, still counts in `unknown_backups`, and `/backup/run` refuses it (`400`).
Its passphrase is never stored, not even in the system keychain.
Setting the same backup up normally later turns it into one of this computer's backups. Response:
`existing: true`, `joined: false`, empty `previous_computers`. Not combinable with `new_instance`
(`400`).

Response:
```
{
  "drive_id": "...",
  "repository_id": "...",
  "existing": true,
  "previous_computers": [
    {"host": "laptop", "folders": ["/home/k/Firma"], "last_backup": "2026-11-20T10:00:00Z"}
  ]
}
```
`existing` is true when an existing backup was opened (e.g. handover to a new computer);
`previous_computers` lists the newest backup of each computer that used it; `joined` is true when it
was already used by this computer, and then `added_folders` names the folders that were new to it.

## Start Backup
`POST /v1/backup/run`

Request:
```
{
  "drive_id": "...",
  "passphrase": "..."
}
```

Response:
```
{"status": "started"}
```

## List Snapshots
`POST /v1/snapshots`

Request:
```
{
  "drive_id": "...",
  "passphrase": "..."
}
```

Response:
```
{"snapshots": [{"id": "...", "time": "..."}]}
```

## Snapshot Stats
`POST /v1/snapshots/stats`

Counts the whole snapshot. With `paths` (folders as returned by the browse API,
`entries[].path`), counts only the files under those folders: the Restore screen totals the
folders the user ticked this way.

Request:
```
{
  "drive_id": "...",
  "snapshot_id": "...",
  "paths": [],
  "passphrase": "..."
}
```

Response:
```
{"total_size": 0, "total_file_count": 0}
```

## Browse Snapshot
`POST /v1/snapshots/browse`

Lists one directory level inside a snapshot (not the whole tree), so the UI can build an
expandable folder view. Omit `path` (or send `null`/`""`) to list the top level, which is
the backed-up folders' common parent (e.g. shows "Documents", "Pictures", ...) rather than
the whole filesystem root. Pass a `path` from a previous response's `entries[].path` to list
that folder's contents.

Request:
```
{
  "drive_id": "...",
  "snapshot_id": "...",
  "path": null,
  "passphrase": "..."
}
```

Response:
```
{
  "entries": [
    {"name": "Documents", "path": "/home/user/Documents", "type": "dir", "size": null, "mtime": null},
    {"name": "notes.txt", "path": "/home/user/notes.txt", "type": "file", "size": 1234, "mtime": "2026-01-01T00:00:00Z"}
  ]
}
```

## Restore
`POST /v1/restore`

`include_paths` entries are full snapshot-internal paths as returned by the browse API
(`entries[].path`), for files and/or folders. Leave `include_paths` empty to restore
everything. Either way, files land relative to the backed-up folders' common parent (e.g.
`<target_path>/Documents/notes.txt`, not `<target_path>/home/user/Documents/notes.txt`).

`target_path` is a folder the user chose (absolute; it may already hold files, none of which
are overwritten). Without it, send `new_folder`: the agent makes a new folder of that name on
the Desktop (the home folder if there is no Desktop), or "name (2)", "name (3)", … if the name
is taken, so it never restores into a folder that was already there. Characters a folder name
can't have become `-`, and a name Windows reserves (`CON`, `nul.txt`, `COM1`, …) gets `_`
after its first part. If the restore fails or is stopped, the new folder is removed again
while still empty; if it finishes but brought nothing back, the folder is removed and the
request fails with `422`. The response's `target_path` says where the files went. `409` while
a restore check or thorough check of this backup runs.

Request:
```
{
  "drive_id": "...",
  "snapshot_id": "...",
  "target_path": "/home/user/Restore",
  "new_folder": null,
  "include_paths": [],
  "passphrase": "..."
}
```

Response:
```
{"status": "completed", "target_path": "/home/user/Restore"}
```

## Test Restore
`POST /v1/restore/test`

Restores up to 3 files of the backup's newest snapshot from this computer (small ones from
different folders, chosen at random) into a new folder under the system temp dir, compares them
with the originals by SHA-256, deletes the folder and stores the result as
`trusted_drives[].restore_test` (replacing the previous one). Files changed since the backup,
or while the check runs, are skipped. A backup made on another computer has no originals here:
its files are compared by size, and restic checks their contents while restoring. The agent runs
the same check by itself after a backup's first backup, and at startup removes check folders
(`aegis-restore-test-*` directly under the temp dir) left by a check it didn't finish.

Request: `{"drive_id": "...", "passphrase": "..."}` (`passphrase` optional, as for backups).
Response, when the check is done: `{"result": {"epoch": 1796720400, "ok": true}}`. When nothing
was compared, `result` is `null`, nothing is stored, and `skipped` says why: `"no_files"` (the
backup holds none), `"changed"` (every original changed since the backup) or `"stopped"` (the
drive was unplugged or the check stopped). `409` while a backup, restore or check of this backup
runs; a wrong or missing passphrase fails as for `/backup/run`. `500` "This computer has no
room…" when the temp dir can't hold the files (nothing is stored: not a drive problem). A backup
opened with Get files back gets its result in the response only.

## Check Thoroughly
`POST /v1/drives/check-thoroughly`

Reads back all of the backup's data on the drive (what `deep_verify` does after every backup),
once, and answers when it is done. The result is not stored. Unplugging the drive stops it.

Request: `{"drive_id": "...", "passphrase": "..."}` (`passphrase` optional, as for backups) →
Response: `{"outcome": "ok"}`, `"problem"` (the drive holds damaged data) or `"stopped"` (the
drive was unplugged). `409` while a backup, restore or check of this backup runs; `503` while an
update is being installed; `400` for an unknown backup or when its drive isn't plugged in; a wrong or
missing passphrase fails as for `/backup/run`.

## Forget Backup
`POST /v1/drives/discontinue`

Forgets one backup on this computer (its settings and saved passphrase); the drive keeps it.
Request: `{"drive_id": "...", "confirm_label": "<the backup's name>"}` → Response: the status.
A backup opened with Get files back has no name: send `"confirm_label": ""`; it closes, and the
drive offers Get files back again.

## Recovery Kit
`POST /v1/recovery-kit`

Request:
```
{
  "drive_id": "...",
  "destination_dir": "/home/user/Desktop/Aegis-Recovery"
}
```

Response:
```
{"status": "created"}
```

## Eject Drive
`POST /v1/drives/eject`

Request:
```
{"mount_path": "/media/user/USB", "notify": false}
```
`notify` (optional): also report the result as a desktop notification (used by the tray menu).

Response:
```
{"status": "ejected"}
```

## Delete Backup
`POST /v1/drives/delete-backup`

Deletes one backup (its folder and repository) from the plugged-in drive and forgets it on this
computer, including the saved passphrase. Other backups on the drive are kept. Fails with `400`
if the name doesn't match, the drive isn't plugged in, or this backup is backing up or restoring.

Request: `{"drive_id": "...", "confirm_label": "<the backup's name>"}` → Response: status, as
`GET /v1/status`.

## Passphrase Suggestion
`POST /v1/passphrase-suggestion`

Four random words from the EFF large wordlist (7776 words, picked with the operating system's
random source), for the passphrase step of a new backup. Every call is a new draw. The agent
keeps no copy and never logs it.

Request: no body → Response: `{"passphrase": "maple orbit tundra violin"}`

## Passphrase Sheet
`POST /v1/drives/passphrase-sheet`

Returns a printable page (backup name, the passphrase or a blank to write it on, restore steps) as
HTML in the current language. Right after a new backup is set up the app sends the passphrase and
shows the sheet on the last setup step; opened later, without it, the sheet has the blank line.
The page is never logged or written anywhere. A backup opened with Get files back gets the sheet too,
always with the blank line.

Request: `{"drive_id": "...", "passphrase": "...", "kind": "recovery"}` (`passphrase` and `kind`
optional) → Response: `{"html": "<!doctype html>…"}`

`kind: "recovery"`: the passphrase sent is the recovery one (Recovery Passphrase), and the sheet
titles it so. Any other value, or none, is the everyday sheet.

## Recovery Passphrase
`POST /v1/drives/recovery-passphrase`

Adds a second passphrase (four random words, as Passphrase Suggestion) that opens this backup,
for the user to write down. The words are in this one response only: the agent keeps no copy,
never logs them and never saves them to the keychain. Asking again on this computer makes a new
one and removes the one this computer made before (`replaced: true`); one made on another
computer stays. Nothing new is written to the drive outside the backup itself. Order: the new
one is added, checked to open the backup and saved as this computer's recovery passphrase, and
only then the earlier one is removed. If saving fails, the new one is taken out again and the
earlier one keeps working; if only removing the earlier one fails, the new words are still
returned with `replaced: false`: this computer now tracks only the new one. The earlier one still
opens the backup and is no longer treated as this computer's recovery passphrase: a later
recovery passphrase replaces the new one, not that one.

Request: `{"drive_id": "...", "passphrase": "..."}` (`passphrase` = the current one; optional
when it is remembered) → Response: `{"passphrase": "maple orbit tundra violin", "replaced": false}`

`trusted_drives[].recovery_passphrase` in `GET /v1/status` is true once this computer made one.

**Typed passphrase remembered again:** when a backup set to remember its passphrase has none
saved, a passphrase typed into Start Backup, List Snapshots, Snapshot Stats,
Browse, Restore, Test Restore, Check Thoroughly or Recovery Passphrase is saved to the keychain
once it opened the backup (a check stopped by unplugging proves nothing and saves nothing). A
saved one is never overwritten. This repairs a backup whose passphrase was changed on another
computer: the plug-in backup then fails with a wrong passphrase, forgets the saved one, and the
next passphrase the user types is kept. The recovery passphrase this computer tracks is never
saved this way.

## Change Passphrase
`POST /v1/drives/change-passphrase`

Replaces the passphrase of one backup. Order: the new one is added, checked to open the backup,
saved to the keychain (if this backup remembers its passphrase), and only then the old one is
removed. Unplugging or a failure at any step leaves the old or the new one working; a retry
finishes the job. The new passphrase reaches the backup engine on its standard input, never as a
command-line argument or a file. A recovery passphrase made on this computer is never removed;
if it was typed as the current one, `recovery_kept` is true and it keeps working.

A recovery passphrase made on **another** computer can't be told apart from an everyday one: typed
as the current passphrase, it is removed like any old passphrase (`recovery_kept: false`). The app
should say so before the change (it opens the backup only until the change finishes).

Request: `{"drive_id": "...", "passphrase": "...", "new_passphrase": "..."}` (`passphrase`
optional when remembered) → Response: `{"recovery_kept": false}`

Both routes take the backup like a backup run does: none starts on it until they finish.

Errors (both routes, response body is the text or code):
- `400` "This drive isn't set up in Aegis on this computer." (also for a Get files back only backup)
- `400` "Plug in your Aegis drive first." / "A different drive is plugged in. …" / "The drive isn't ready yet. …"
- `400` `enter_your_passphrase`: none sent, none remembered
- `500` `couldn_t_read_the_saved_passph`: the saved passphrase could not be read
- `400` `wrong_passphrase`: nothing changed
- `409` "Wait until this backup's backup or restore has finished, then try again."
- `503` "Aegis is installing an update. Try again in a minute."
- `500` "Backup engine missing. Please reinstall Aegis."
- `500` "Something went wrong. Please try again."

Both routes answer these as codes, which the app words itself: `400` `wrong_passphrase`,
`400` `enter_your_passphrase` (the current passphrase is needed), `500`
`couldn_t_read_the_saved_passph` (the saved passphrase could not be read).

Change Passphrase only:
- `400` `passphrase_too_short`: the new passphrase is shorter than 8 characters
- `400` `invalid_passphrase`: the new passphrase contains a line break
- `400` `same_passphrase`: the new passphrase equals the current one

## Update Backup
`POST /v1/drives/update`

Changes one backup on this computer; every other backup stays as it is. Only `drive_id` is
required.
```
{
  "drive_id": "...",
  "label": "Family laptop",
  "backup_sources": [{"label": "Documents", "path": "~/Documents"}],
  "options": {"exclude_patterns": ["*.iso"], "reminder_days": 3}
}
```
`label` renames it (`400` if another backup uses the name), `backup_sources` replaces its folders,
`options` changes only the options sent (the fields of `trusted_drives[].options`):

- `include_patterns` / `exclude_patterns`: back up only / skip files and folders matching these.
  Folders marked with a standard `CACHEDIR.TAG` file are always left out too (only the folder and
  the tag are saved), unless one of the backup sources is itself marked: then the marker skips nothing.
- `retention`: clean up old backups of this computer (never fewer than `min_snapshots`).
- `quick_verify`: quick check after each backup; `deep_verify`: also read back all data.
- `delete_oldest_when_full` (default true): before each backup, while the drive has under 10% free,
  delete this computer's oldest backups one at a time (never the 3 newest) and notify.
- `auto_backup_on_insert` (default true): back up when the drive is plugged in (needs the
  passphrase remembered).
- `remember_passphrase`: keep the passphrase in the system keychain. Turning it off deletes this
  backup's saved passphrase only. Always false while `paranoid_mode` is on.
- `reminder_days` (default 7, 0 = off): notify once per day if this backup hasn't run in this many
  days and its drive isn't connected.
- `backup_interval_hours` (default 0 = off): while the drive stays plugged in, back up again once
  this many hours have passed since the last backup.

`404` for an unknown `drive_id`. Response: the status.

## Confirm Changes
`POST /v1/drives/confirm-changes`

"Everything is fine" on a held backup: clears `trusted_drives[].options.cleanup_hold`, so the
next backup cleans up old versions again. Changes this computer's settings only: works with the
drive unplugged and while a backup runs.

Request: `{"drive_id": "..."}`

Response: `{"status": "confirmed"}`. Errors: `400` for an unknown `drive_id`, `503` while an
update installs (see Maintenance Hold), `500` if the settings couldn't be saved.

## Source Code
`POST /v1/source-code`

Request: `{}` (JSON; the body is required so other web pages cannot call it without
passing the origin check).

Opens Aegis's source code page (https://github.com/stcksmsh/aegis) in the default browser; the
address is fixed. Response: `204`, or `500` if no browser could be started.

## Download Page
`POST /v1/download-page`

The same for Aegis's download page (https://kostavukicevic.com/aegis/), behind "Reinstall
Aegis" when its backup program is missing. Request `{}`; response as for Source Code.

## Report
`GET /v1/report`

Report a problem: a short report as `text/plain`. The app version, the system and its version,
the plugged-in drive's file system, the number of backups, each backup's last result (its
problem `code`, `ok` or `not run yet`, under the first 8 characters of its id, no names), then
`Log (newest last):` and the last 100 lines of today's and yesterday's log (`No log file yet.`
on a fresh install). Log lines longer than 400 characters are cut.

Every log line is scrubbed first: the home folder becomes `<home>`; anything below a backed-up
folder or the drive becomes `<file>`; user and computer names become `<user>`, backup and
folder names `<backup>`, drive names `<drive>`, email addresses `<email>`; ids of 16 or more
hex characters (drives, backups, versions) keep their first 8. Passphrases are never logged.

## Report: Save Full Log
`POST /v1/report/save`

Request: `{"path": "/abs/path/Aegis log.txt"}`, a path picked in the app's save dialog (which
asks before replacing a file). Writes the same report with every scrubbed line of today's and
yesterday's log. Response: `204`. Errors: `400` (plain sentence) unless the path is absolute,
ends in `.txt` and its folder exists; `500` if the file couldn't be written.

## Report: Open
`POST /v1/report/open`

Request: `{"to": "github" | "email", "text": "..."}`, the report as the user left it.
Opens, in the default browser or mail app, a new issue
`https://github.com/stcksmsh/aegis/issues/new?template=bug_report.yml&labels=bug&title=…&body=…`
or `mailto:support.aegis@kostavukicevic.com?subject=…&body=…`. The body is the text and a line
asking to attach the full log; the address stays under 6000 characters (email: 1800) by
dropping log lines (after `Log (newest last):`), oldest first, never the user's own text.
Before opening, the address must start with one of those two prefixes and its query be
percent-encoded `name=value` pairs. Response: `204`. Errors: `400` (plain sentence) when the
text is too long for a link even without log lines; `500` if nothing could be opened.

## Support Page
`POST /v1/support-page`

Settings > About > Support Aegis: opens https://github.com/sponsors/stcksmsh, the one exact
address besides the two above that the report's open accepts. Request `{}`; response as for
Source Code.

## Cancel Backup
`POST /v1/backup/cancel`

Request: `{"drive_id": "..."}`

Stops that backup, running or waiting for its turn on the drive; other backups go on. A stopped
backup is not a failure: its entry in `last_runs` (and `last_run`, if it was its) goes back to
the run before, and its id is in `stopped_drive_ids` until it runs again. Nothing on the drive
changes except unused pieces of the stopped run, which a later cleanup removes. Response: `204`.
This only asks the backup to stop: if it is already finishing when the request arrives, it
completes normally and its result (success, or a real problem such as a full drive) shows as usual.
Errors: `400` if that backup isn't running, `409` while it cleans up old versions or checks the
backup (cleanup is never stopped halfway; both end soon), `503` while an update installs (see
Maintenance Hold).

## Cancel Restore
`POST /v1/restore/cancel`

Stops the running restore, if any. The pending `POST /v1/restore` then fails with `409`
"Restore stopped…". Response: `204`.

## Maintenance Hold
`POST /v1/maintenance`

Used by the app before installing an update. `{"hold": true}` fails with `409` while a backup,
restore, restore check or drive setup runs; once held, new ones are refused with `503`. `{"hold": false}` releases it. Response: `204`.
