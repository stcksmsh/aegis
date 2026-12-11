# Microsoft Store package (maintainers)

Aegis will also be in the Microsoft Store as **Aegis Backup** (the listing isn't live yet). The Store build is the normal
Windows app built with the cargo feature `store`, packed as an MSIX:

- no built-in updater, and no Updates section in Settings: the Store updates the app;
- start at login is the package's startup task (`AegisStartup` in `apps/ui/msix/AppxManifest.xml`),
  turned on once at first launch like the normal build, and switched by Settings → Start at login.
  Windows' own list (Settings → Apps → Startup) can also turn it off; Aegis then can't turn it back
  on (Windows' rule), and the switch says it couldn't change the setting.

Files: `apps/ui/msix/AppxManifest.xml` (template), `scripts/make-msix.ps1` (fills it and runs
`makeappx pack`), the `msix` jobs in `.github/workflows/release.yml` and `ci.yml`.

## Identity

From Partner Center (Product identity). They must match exactly or the upload is refused:

| Manifest field | Value |
|---|---|
| Identity Name | `stcksmsh.AegisBackup` |
| Publisher | `CN=055D339A-E7FC-4D9E-A433-6DE91082B0F0` |
| PublisherDisplayName | `stcksmsh` |
| DisplayName | Aegis Backup |

## Version

The package version is `X.Y.Z.0`, from `tauri.conf.json` `version` with any pre-release part dropped
(`1.1.0-beta.1` → `1.1.0.0`). The Store keeps the last field for itself, and every submission must
have a higher version than the one before. So upload only one build per `X.Y.Z`: a beta and the final
release of the same version get the same package version. Normally upload final releases only.

## Uploading a release

1. Tag the release as usual. `release.yml` attaches `Aegis-Backup_<version>_x64.msix` to the GitHub
   Release. It is unsigned: the Store signs it. It isn't in `latest.json` or the update feeds.
2. Download that file from the release.
3. Partner Center → Apps and games → Aegis Backup → **Start update** (or the open submission) →
   **Packages** → drag in the `.msix` → **Save**. Partner Center checks the identity and version.
4. Update **Store listings** (what's new: from `CHANGELOG.md`) if needed → **Submit for
   certification**.
5. Certification takes from a few hours to a few days. The Store then offers the update to
   everyone who installed from the Store.

The package asks for `runFullTrust` (a normal desktop program). Certification asks why: Aegis is a
desktop backup program that runs the bundled restic and reads the user's chosen folders and USB
drives.

## What CI checks (`msix` job in ci.yml)

On a Windows runner, with no Windows machine here, the job:

- builds the Store flavour and the MSIX, checks the version rule (`make-msix.ps1 -SelfTest`);
- signs a copy with a throwaway certificate whose subject is the Publisher above, installs it with
  `Add-AppxPackage`, and checks the installed identity;
- starts the installed app and checks that it runs from the package, that the agent answers on
  `127.0.0.1:7878` and finds the bundled restic;
- runs the full backup, browse and restore test (`tests/e2e.py`) against a virtual drive through
  the packaged app, so restic and the restore kit run from inside the package;
- stops the app, starts it again and checks that the settings read back are the same (inside a
  package, AppData is redirected to the package's own folder; the agent must still read its own
  files);
- uploads the agent log (artifact `msix-agent-log`) and uninstalls.

## What CI doesn't check: test on a real Windows computer

Install the test-signed MSIX from a CI run (or the Store build once it's live) and check:

- **Plugging in a USB drive** starts the backup (drive arrival; CI only has a virtual drive that is
  already attached).
- **Remember passphrase**: the passphrase is saved in Credential Manager and used at the next plug-in
  (CI runs with Remember off).
- **Start at login**: after the first launch, Aegis appears in Settings → Apps → Startup as on;
  after signing out and in, it starts in the tray without opening the window; the Settings switch
  turns it off and on.
- **Tray icon**, notifications and the window opening when a backup needs you.
- **Open log files** and the log path in the user guide: inside the package the logs should be under
  `%LOCALAPPDATA%\Packages\stcksmsh.AegisBackup_…\LocalCache\Local\aegis\Aegis\data\logs`.
- Installing the Store build next to the normal installer build: both use port 7878 and the same
  settings names, so only one should run at a time.
- Uninstalling removes the package's own settings and logs; backups on drives stay.
