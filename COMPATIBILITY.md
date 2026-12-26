# Compatibility contract

Backup drives outlive app versions, and one drive is often used by computers running different
Aegis versions. These rules keep that safe. CI enforces the ones marked **(tested)**.

## Versions

Aegis follows SemVer:

- **Patch (1.0.x):** fixes only. No change to what is written on drives or in the config.
- **Minor (1.x):** additive only. New optional fields and new API endpoints. Every 1.x reads
  what any other 1.x wrote.
- **Major (x.0):** may change the drive format, repo version or config incompatibly. Only with
  explicit user consent and a migration that keeps a working copy until it succeeds.

The app looks for updates in feeds, one per track:

- `track-X.Y` (fixes for X.Y; not read when `update_policy` is `all`) and `track-X` (newer minors)
  are read by every X.Y app whose updates are on.
- `track-beta` is read only by apps from 1.1 on with `beta_updates` on. A pre-release found in any
  feed is ignored by everyone else, also when they are running one.
- A feed that is missing or can't be reached is skipped; the others still count.

## Drive format

`.aegis/drive.json` has a `drive_format` integer (`src/drive.rs`, `DRIVE_FORMAT`).

| Format | Written by | Layout |
|---|---|---|
| 2 | 1.x | `instances: [id…]`; each has `.aegis/instances/<id>/instance.json` with `repo_path` |

- An app reads every format up to its own maximum. **(tested: fixtures)**
- Format 2 is the first public format (there is no format 1 in the wild; pre-1.0 drives are
  not supported).
- A drive with a newer format than the app knows is never written to. **(tested)**
- Unknown fields in `drive.json` and `instance.json` are kept on rewrite. **(tested)**
- `instance.json` reserves `label_enc`, `label_kdf`, `label_nonce` (encrypted labels, planned
  for 1.0.x). Readers must ignore them until they are used.
- Everything read from a drive is untrusted: ids are hex-only, `repo_path` must be
  `.aegis/instances/<id>/repo`, labels are sanitized.

## restic repositories

- Repositories use restic repo **version 2** (readable by restic 0.14+).
- The bundled restic (`scripts/restic.sha256`, pinned SHA256) may only be upgraded to a version
  that reads and writes repo version 2 without migrating it.
- Snapshots record the computer's name as host; cleanup only prunes this computer's snapshots,
  grouped by host + folders. **(tested with two hosts)**
- A recovery passphrase and a changed passphrase (1.1) are ordinary restic keys inside the
  repository: the drive format does not change and older versions open the backup with any
  passphrase that has a key. **(tested on the format 2 fixture)**

## Agent config

`config.json` has `config_version` (`src/config.rs`, `CONFIG_VERSION`; absent = 1).

- Newer versions migrate older configs forward on load.
- Unknown fields at the top level and in each trusted-drive entry are kept on save, so an older
  1.x can run after a newer one (downgrade within a major still starts). **(tested)**
  New settings must go in one of those two places.
- **Config 2 (1.1):** the backup options (folders to skip, cleanup, checks, plug-in backups,
  remembering the passphrase, reminders) belong to each backup: `trusted_drives.<id>.options`.
  Loading a config 1 copies its computer-wide options into every backup once and sets
  `config_version` to 2. Config 2 still writes the old computer-wide fields at the top level as a
  frozen copy: set from the config 1 values (defaults on a new config), never read and never
  changed by later edits. An older 1.x after a downgrade starts and uses that frozen copy for
  every backup; the per-backup options stay in the file untouched. Back on 1.1, each backup has
  the options it had before the downgrade: changes made meanwhile in the older version, and
  backups it set up, start from the defaults. **(tested)**
- `trusted_drives.<id>.recovery_key_id` (1.1, optional): the restic key of the recovery
  passphrase this computer made, so the next one replaces it and a passphrase change keeps it.
  Older versions keep it untouched.
- `trusted_drives.<id>.options.cleanup_hold` and `.options.last_file_count` (1.1, optional):
  a backup held after a mass change (no old version deleted until the user confirms) and the
  file count of its last finished run. Absent = not held / count unknown (no trigger on the
  next run). Written only when set, never at the top level. 1.0.x keeps `options` untouched
  and ignores them; `options` is new in 1.1, so no released version drops them.
- `beta_updates` (1.1, optional, top level): whether to get beta versions. Absent = never chosen:
  off, except that a pre-release turns it on and saves it when it loads the config. A saved value
  is never changed by Aegis itself. Older versions keep it untouched. **(tested)**
- `last_runs` (1.1, optional, top level): each backup's last finished run, keyed by backup id,
  so a failed backup's problem survives a restart. Written only when not empty; entries of
  backups no longer set up are dropped on the next run; an entry that doesn't parse is dropped
  on load (a run summary is not worth refusing to start). Older versions keep it untouched as an
  unknown top-level field. It is at the top level, not in `trusted_drives.<id>`, because the
  restore-only reader of drive entries would otherwise need to know about it. A run's `code`
  (also in `/v1/status`) is optional: absent = nothing went wrong, or a run saved before it.

## Restore kit on the drive

`AEGIS-RESTORE/kit.json` has `kit_version` (`src/kit.rs`, `KIT_VERSION`). Bump it whenever a
script or README changes. Aegis refreshes older kits after a backup and never downgrades a newer
one. **(tested)**

## Agent ↔ UI API

Today the UI embeds the agent, so both always match. Before the agent ships separately (Windows
service, 1.1), add an `api_version` handshake to `/v1/status`.

## Fixtures

`tests/fixtures/` holds real drives written by each release that changed the on-disk layout.
`src/compat_tests.rs` opens, restores and backs up each one. **Never edit a fixture**; add a new
one when a release writes something new.
