use crate::backup::run_backup;
use crate::drive::{read_marker, DriveMarker, DRIVE_FORMAT};
use crate::keychain;
use crate::logging::Redact;
use crate::state::{RunPhase, RunResult, RunStatus, SharedState};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_os = "linux")]
use tokio::sync::mpsc;
use tokio::time::{sleep, Duration};
use tracing::{debug, error, info, warn};

pub enum UsbWatcher {
    #[cfg(target_os = "linux")]
    Linux(LinuxWatcher),
    #[cfg(not(target_os = "linux"))]
    Stub(StubWatcher),
}

impl UsbWatcher {
    pub async fn run(self, state: SharedState) -> anyhow::Result<()> {
        match self {
            #[cfg(target_os = "linux")]
            UsbWatcher::Linux(watcher) => watcher.run(state).await,
            #[cfg(not(target_os = "linux"))]
            UsbWatcher::Stub(watcher) => watcher.run(state).await,
        }
    }
}

pub fn build_watcher() -> anyhow::Result<UsbWatcher> {
    #[cfg(target_os = "linux")]
    {
        Ok(UsbWatcher::Linux(LinuxWatcher::new()?))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(UsbWatcher::Stub(StubWatcher))
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
enum UsbEvent {
    Added(PathBuf),
    Removed(PathBuf),
}

#[cfg(target_os = "linux")]
pub struct LinuxWatcher;

#[cfg(target_os = "linux")]
impl LinuxWatcher {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self)
    }

    pub async fn run(self, state: SharedState) -> anyhow::Result<()> {
        let (tx, mut rx) = mpsc::channel(64);
        tokio::task::spawn_blocking(move || {
            if let Err(err) = monitor_usb(tx) {
                tracing::error!("udev monitor failed: {}", Redact::new(err));
            }
        });

        // Scan existing mounts on startup.
        scan_existing_mounts(&state).await;
        // Scan block devices on startup to catch unmounted USB drives.
        scan_existing_devices(&state).await;

        while let Some(event) = rx.recv().await {
            match event {
                UsbEvent::Added(devnode) => {
                    if let Err(err) = handle_added(&state, &devnode).await {
                        error!("Handle add failed: {}", Redact::new(err));
                    }
                }
                UsbEvent::Removed(devnode) => {
                    if let Err(err) = handle_removed(&state, &devnode).await {
                        error!("Handle remove failed: {}", Redact::new(err));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn monitor_usb(sender: mpsc::Sender<UsbEvent>) -> anyhow::Result<()> {
    use udev::{EventType, MonitorBuilder};
    debug!("Starting udev monitor for block devices");
    let monitor = MonitorBuilder::new()?.match_subsystem("block")?.listen()?;
    // The socket is nonblocking: iter() ends as soon as no event is queued, so keep polling.
    loop {
        let Some(event) = monitor.iter().next() else {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        };
        let event_type = event.event_type();
        let device = event.device();
        let devtype = device
            .property_value("DEVTYPE")
            .and_then(|v| v.to_str())
            .unwrap_or("");
        let devnode = device.devnode().map(PathBuf::from);
        let id_bus = device
            .property_value("ID_BUS")
            .and_then(|v| v.to_str())
            .unwrap_or("");
        let fs_usage = device
            .property_value("ID_FS_USAGE")
            .and_then(|v| v.to_str())
            .unwrap_or("");
        let is_usb = is_usb_device(&device);
        let removable = device
            .attribute_value("removable")
            .and_then(|v| v.to_str())
            .unwrap_or("");
        debug!(
            "udev event: action={:?} devtype={} devnode={} usb={} removable={} id_bus={} fs_usage={}",
            event_type,
            devtype,
            devnode.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".to_string()),
            is_usb,
            removable,
            id_bus,
            fs_usage
        );
        if devtype != "partition" && devtype != "disk" {
            continue;
        }
        if !is_usb {
            continue;
        }
        if let Some(devnode) = devnode {
            match event_type {
                EventType::Add => {
                    if !handle_on_add(
                        devtype,
                        has_partition_table(&device),
                        has_partitions(&device),
                    ) {
                        debug!("Skipping partitioned disk {}", devnode.display());
                        continue;
                    }
                    debug!("USB partition detected: {}", devnode.display());
                    let _ = sender.blocking_send(UsbEvent::Added(devnode));
                }
                EventType::Remove => {
                    debug!("USB partition removed: {}", devnode.display());
                    let _ = sender.blocking_send(UsbEvent::Removed(devnode));
                }
                _ => {}
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub struct StubWatcher;

#[cfg(not(target_os = "linux"))]
impl StubWatcher {
    pub async fn run(self, state: SharedState) -> anyhow::Result<()> {
        // Scan already-mounted removable volumes on startup.
        scan_existing_mounts(&state).await;

        let wake = std::sync::Arc::new(tokio::sync::Notify::new());
        if let Err(err) = crate::usb_events::subscribe(wake.clone()) {
            warn!("Drive events unavailable, checking for drives every 3 s: {err:#}");
        }
        let mut timer = crate::usb_events::RescanTimer::new();
        let mut known: std::collections::HashSet<PathBuf> =
            removable_mount_points().into_iter().collect();
        loop {
            timer.wait(&wake).await;
            let current: std::collections::HashSet<PathBuf> =
                removable_mount_points().into_iter().collect();
            if current != known {
                timer.settled();
            }
            for mount in current.difference(&known) {
                debug!("Removable volume appeared: {}", mount.display());
                if let Err(err) = handle_added(&state, mount).await {
                    error!("Handle add failed: {}", Redact::new(err));
                }
            }
            for mount in known.difference(&current) {
                debug!("Removable volume vanished: {}", mount.display());
                if let Err(err) = handle_removed(&state, mount).await {
                    error!("Handle remove failed: {}", Redact::new(err));
                }
            }
            known = current;
        }
    }
}

/// Removable, mounted volumes on non-Linux platforms (via `sysinfo`).
#[cfg(not(target_os = "linux"))]
fn removable_mount_points() -> Vec<PathBuf> {
    use sysinfo::Disks;
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|disk| is_removable_disk(disk))
        .map(|disk| disk.mount_point().to_path_buf())
        .collect()
}

/// sysinfo's `is_removable()` reports ejectable media; on macOS, external USB hard
/// drives mounted under /Volumes are often not flagged removable, so treat any
/// non-root volume mounted there as a candidate too.
#[cfg(not(target_os = "linux"))]
pub(crate) fn is_removable_disk(disk: &sysinfo::Disk) -> bool {
    // Can't back up to it; also skips mounted installer images (.dmg) on macOS.
    if disk.is_read_only() {
        return false;
    }
    if disk.is_removable() {
        return true;
    }
    // Windows reports USB hard drives/SSDs as fixed disks; a drive Aegis already set up counts.
    if crate::drive::marker_path(disk.mount_point()).exists() {
        return true;
    }
    if cfg!(target_os = "macos") {
        let mount = disk.mount_point();
        return mount.starts_with("/Volumes/") && mount != std::path::Path::new("/");
    }
    false
}

async fn scan_existing_mounts(state: &SharedState) {
    debug!("Scanning existing mounts for USB drives");
    let mounts = mount_table();
    for (dev, _mount) in mounts {
        #[cfg(target_os = "linux")]
        if !is_usb_devnode(&dev) {
            continue;
        }
        debug!("Existing USB mount detected for {}", dev.display());
        if let Err(err) = handle_added(state, &dev).await {
            error!("Initial mount scan failed: {}", Redact::new(err));
        }
    }
}

#[cfg(target_os = "linux")]
async fn scan_existing_devices(state: &SharedState) {
    debug!("Scanning existing USB block devices");
    let devnodes: Vec<(PathBuf, String)> = {
        let mut collected: Vec<(PathBuf, String)> = Vec::new();
        let mut enumerator = match udev::Enumerator::new() {
            Ok(enumerator) => enumerator,
            Err(err) => {
                error!("Failed to init udev enumerator: {}", Redact::new(err));
                return;
            }
        };
        if let Err(err) = enumerator.match_subsystem("block") {
            error!("Failed to match block subsystem: {}", Redact::new(err));
            return;
        }
        let devices = match enumerator.scan_devices() {
            Ok(devices) => devices,
            Err(err) => {
                error!("Failed to scan udev devices: {}", Redact::new(err));
                return;
            }
        };
        for device in devices {
            let devtype = device
                .property_value("DEVTYPE")
                .and_then(|v| v.to_str())
                .unwrap_or("");
            if devtype != "partition" && devtype != "disk" {
                continue;
            }
            if !is_usb_device(&device) {
                continue;
            }
            if !handle_on_add(
                devtype,
                has_partition_table(&device),
                has_partitions(&device),
            ) {
                continue;
            }
            let removable = device
                .attribute_value("removable")
                .and_then(|v| v.to_str())
                .unwrap_or("");
            if let Some(devnode) = device.devnode() {
                collected.push((PathBuf::from(devnode), removable.to_string()));
            }
        }
        collected
    };

    for (devnode, removable) in devnodes {
        debug!(
            "Existing USB block device detected: {} removable={}",
            devnode.display(),
            removable
        );
        if let Err(err) = handle_added(state, &devnode).await {
            error!("Existing device handling failed: {}", Redact::new(err));
        }
    }
}

async fn handle_added(state: &SharedState, devnode: &Path) -> anyhow::Result<()> {
    debug!("Handling USB add for {}", devnode.display());
    let mount_path = wait_for_mount(devnode).await;
    let Some(mount_path) = mount_path else {
        info!("USB device present but not mounted: {}", devnode.display());
        let mut guard = state.write().await;
        guard.drive_status.connected = true;
        guard.drive_status.clear_drive();
        guard.drive_status.mount_path = None;
        guard.drive_status.devnode = Some(devnode.to_string_lossy().to_string());
        return Ok(());
    };
    debug!("USB device mounted at {}", mount_path.display());

    let marker = read_marker(&mount_path)?;
    if let Some(marker) = marker {
        let (instance_ids, unknown) = {
            let guard = state.read().await;
            (
                trusted_instances(&guard.config, &marker),
                unknown_backups(&guard.config, &marker),
            )
        };
        let trusted = !instance_ids.is_empty();
        debug!(
            "USB handle_added: devnode={} drive_id={} trusted_instances={}",
            devnode.display(),
            marker.drive_id,
            instance_ids.len()
        );

        {
            let mut guard = state.write().await;
            let label = instance_ids
                .first()
                .and_then(|id| guard.config.trusted_drives.get(id))
                .and_then(|d| d.label.clone())
                .or_else(|| marker.label.clone());
            guard.drive_status.connected = true;
            guard.drive_status.trusted = trusted;
            guard.drive_status.drive_id =
                Some(instance_ids.first().unwrap_or(&marker.drive_id).clone());
            guard.drive_status.instance_ids = instance_ids.clone();
            guard.drive_status.unknown_backups = unknown;
            guard.drive_status.label = label;
            guard.drive_status.mount_path = Some(mount_path.to_string_lossy().to_string());
            guard.drive_status.devnode = Some(devnode.to_string_lossy().to_string());
            for id in &instance_ids {
                guard.config.update_last_seen(id);
            }
            if trusted {
                let _ = guard.config.save();
            }
        }

        if trusted {
            crate::notifications::notify_trusted_device(marker.label.as_deref().unwrap_or("drive"));
            for id in &instance_ids {
                attempt_auto_backup(state, id, &mount_path).await;
            }
        }
    } else {
        debug!(
            "USB handle_added: devnode={} mount_path={} no marker (unknown drive)",
            devnode.display(),
            mount_path.display()
        );
        let mut guard = state.write().await;
        guard.drive_status.connected = true;
        guard.drive_status.clear_drive();
        guard.drive_status.mount_path = Some(mount_path.to_string_lossy().to_string());
        guard.drive_status.devnode = Some(devnode.to_string_lossy().to_string());
    }

    Ok(())
}

/// Instances on this drive that this computer backs up to, sorted for a stable order.
/// Empty for drives written by a newer Aegis (never touched until updated).
fn trusted_instances(config: &crate::config::AgentConfig, marker: &DriveMarker) -> Vec<String> {
    if marker.drive_format > DRIVE_FORMAT {
        warn!("drive was set up by a newer Aegis; ignoring until updated");
        return Vec::new();
    }
    let mut ids: Vec<String> = config
        .trusted_drives
        .iter()
        .filter(|(_, d)| d.drive_id == marker.drive_id)
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

/// How many backups on this drive this computer doesn't know (another computer made them),
/// which is what the "drive already has backups" screen asks about. Zero for a drive this
/// computer already backs up to (it is in use here; its other backups stay reachable through
/// Add backup) and for drives written by a newer Aegis, which stay untouched until updated.
pub(crate) fn unknown_backups(config: &crate::config::AgentConfig, marker: &DriveMarker) -> u32 {
    if marker.drive_format > DRIVE_FORMAT || !trusted_instances(config, marker).is_empty() {
        return 0;
    }
    let ids: std::collections::HashSet<&String> = marker.instances.iter().collect();
    ids.into_iter()
        .filter(|id| !config.trusted_drives.contains_key(*id))
        .count() as u32
}

async fn handle_removed(state: &SharedState, devnode: &Path) -> anyhow::Result<()> {
    let was_ids = {
        let guard = state.read().await;
        let ids = guard.drive_status.instance_ids.clone();
        if let Some(mount_path) = &guard.drive_status.mount_path {
            if let Some(device) = resolve_device_for_mount(Path::new(mount_path)) {
                if device != devnode {
                    debug!(
                        "USB handle_removed: devnode={} not current drive, ignoring",
                        devnode.display()
                    );
                    return Ok(());
                }
            }
        }
        ids
    };
    debug!(
        "USB handle_removed: devnode={} instances={:?} clearing drive_status",
        devnode.display(),
        was_ids
    );

    let mut guard = state.write().await;
    guard.drive_status.connected = false;
    guard.drive_status.clear_drive();
    guard.drive_status.mount_path = None;
    guard.drive_status.devnode = None;

    crate::restore_only::forget(&mut guard);

    for id in &was_ids {
        if let Some(cancel) = guard.running_cancel_tokens.remove(id) {
            cancel.cancel();
        }
        if let Some(cancel) = guard.restore_tests.remove(id) {
            cancel.cancel();
        }
        if let Some(cancel) = guard.thorough_checks.remove(id) {
            cancel.cancel();
        }
        if guard.restore_drive_id.as_deref() == Some(id.as_str()) {
            guard.restore_drive_id = None;
            if let Some(cancel) = guard.restore_cancel_token.take() {
                cancel.cancel();
            }
        }
        if guard.running_drive_ids.remove(id) {
            guard.backup_progress.remove(id);
            guard.record_run(RunResult {
                drive_id: Some(id.clone()),
                status: RunStatus::Failed,
                phase: RunPhase::Completed,
                started_epoch: now_epoch(),
                finished_epoch: Some(now_epoch()),
                message: crate::i18n::t("unplugged_during_backup"),
                interrupted: true,
                snapshot_id: None,
                repository_id: None,
                data_added: None,
                files_processed: None,
                drive_almost_full: false,
                code: Some(crate::state::codes::UNPLUGGED.to_string()),
                extra: Default::default(),
            });
        }
    }
    Ok(())
}

pub(crate) async fn attempt_auto_backup(state: &SharedState, drive_id: &str, mount_path: &Path) {
    let auto = {
        let guard = state.read().await;
        guard
            .config
            .trusted_drives
            .get(drive_id)
            .is_some_and(|d| d.options.auto_backup_on_insert)
    };
    if !auto {
        return;
    }
    start_backup_if_eligible(state, drive_id, mount_path).await;
}

/// Starts a backup for `drive_id` if none is already running, paranoid mode is off, and a
/// stored passphrase is available. Shared by auto-backup-on-insert and the periodic-while-plugged-in check.
async fn start_backup_if_eligible(state: &SharedState, drive_id: &str, mount_path: &Path) {
    let config = { state.read().await.config.clone() };
    {
        let guard = state.read().await;
        if guard.running_drive_ids.contains(drive_id) {
            return;
        }
    }
    if config.paranoid_mode {
        info!("Paranoid mode enabled; waiting for manual passphrase entry");
        return;
    }

    let remember = config
        .trusted_drives
        .get(drive_id)
        .is_some_and(|d| d.options.remember_passphrase);
    let passphrase = if remember {
        match keychain::get_passphrase(drive_id) {
            Ok(Some(value)) => Some(value),
            Ok(None) => None,
            Err(err) => {
                warn!("Keychain read failed: {}", Redact::new(err));
                None
            }
        }
    } else {
        None
    };

    let Some(passphrase) = passphrase else {
        debug!("No stored passphrase; waiting for manual backup");
        return;
    };

    {
        let mut guard = state.write().await;
        if guard.update_hold {
            debug!("update installing; skipping automatic backup");
            return;
        }
        // Checked again under the write lock: a passphrase change may have taken it meanwhile.
        if !guard.running_drive_ids.insert(drive_id.to_string()) {
            return;
        }
    }
    let state_clone = state.clone();
    let drive_id = drive_id.to_string();
    let mount = mount_path.to_path_buf();
    tokio::spawn(async move {
        let result = run_backup(state_clone.clone(), drive_id.clone(), mount, passphrase).await;
        {
            let mut guard = state_clone.write().await;
            guard.running_drive_ids.remove(&drive_id);
            guard.backup_progress.remove(&drive_id);
            guard.running_cancel_tokens.remove(&drive_id);
        }
        if let Err(err) = result {
            // The remembered passphrase no longer opens the backup (changed on another
            // computer): forget it, so Aegis asks for it instead of failing at every plug-in.
            if err.to_string() == crate::restic::WRONG_PASSPHRASE {
                if let Err(e) = keychain::delete_passphrase(&drive_id) {
                    warn!("Keychain delete failed: {}", Redact::new(e));
                }
            }
            error!("Auto backup failed: {}", Redact::new(err));
        }
    });
}

async fn wait_for_mount(devnode: &Path) -> Option<PathBuf> {
    for _ in 0..100 {
        if let Some(mount) = find_mount_for_device(devnode) {
            return Some(mount);
        }
        sleep(Duration::from_millis(100)).await;
    }
    debug!(
        "No mount found for {} after waiting; marking drive as connected (unmounted).",
        devnode.display()
    );
    None
}

pub fn find_mount_for_device(devnode: &Path) -> Option<PathBuf> {
    let devnode_canon = std::fs::canonicalize(devnode).ok()?;
    let mounts = mount_table();
    for (device, mount) in mounts {
        if std::fs::canonicalize(&device).ok().as_ref() == Some(&devnode_canon) {
            return Some(mount);
        }
    }
    None
}

pub fn resolve_device_for_mount(mount: &Path) -> Option<PathBuf> {
    let mounts = mount_table();
    for (device, mount_path) in mounts {
        if mount_path == mount {
            return Some(device);
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn mount_table() -> Vec<(PathBuf, PathBuf)> {
    let content = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    content
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 {
                return None;
            }
            Some((
                PathBuf::from(parts[0]),
                PathBuf::from(unescape_mount(parts[1])),
            ))
        })
        .collect()
}

/// Non-Linux has no devnode concept; the mount path doubles as the device identifier.
#[cfg(not(target_os = "linux"))]
fn mount_table() -> Vec<(PathBuf, PathBuf)> {
    removable_mount_points()
        .into_iter()
        .map(|mount| (mount.clone(), mount))
        .collect()
}

#[cfg(target_os = "linux")]
fn unescape_mount(input: &str) -> String {
    input
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

#[cfg(target_os = "linux")]
fn is_usb_devnode(devnode: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    use udev::{Device, DeviceType};

    let metadata = match std::fs::metadata(devnode) {
        Ok(meta) => meta,
        Err(_) => return false,
    };
    let device = match Device::from_devnum(DeviceType::Block, metadata.rdev()) {
        Ok(dev) => dev,
        Err(_) => return false,
    };

    let mut current = Some(device);
    while let Some(dev) = current {
        if dev
            .property_value("ID_BUS")
            .and_then(|v| v.to_str())
            .map(|v| v == "usb")
            .unwrap_or(false)
        {
            return true;
        }
        current = dev.parent();
    }
    false
}

/// A whole disk with partitions never gets mounted itself; its partitions arrive as their
/// own events. Waiting for its mount would hold those partitions back ~10 s. A disk with
/// an empty partition table has no partition events, so it is still reported.
#[cfg(target_os = "linux")]
fn handle_on_add(devtype: &str, has_partition_table: bool, has_partitions: bool) -> bool {
    !(devtype == "disk" && has_partition_table && has_partitions)
}

#[cfg(target_os = "linux")]
fn has_partition_table(device: &udev::Device) -> bool {
    device.property_value("ID_PART_TABLE_TYPE").is_some()
}

/// The kernel creates a disk's partition entries in sysfs before it announces the disk.
#[cfg(target_os = "linux")]
fn has_partitions(device: &udev::Device) -> bool {
    std::fs::read_dir(device.syspath())
        .map(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().join("partition").exists())
        })
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn is_usb_device(device: &udev::Device) -> bool {
    if device
        .property_value("ID_BUS")
        .and_then(|v| v.to_str())
        .map(|v| v == "usb")
        .unwrap_or(false)
    {
        return true;
    }
    if is_removable_device(device) {
        return true;
    }
    let mut current = device.parent();
    while let Some(dev) = current {
        if dev
            .property_value("ID_BUS")
            .and_then(|v| v.to_str())
            .map(|v| v == "usb")
            .unwrap_or(false)
        {
            return true;
        }
        if is_removable_device(&dev) {
            return true;
        }
        current = dev.parent();
    }
    false
}

#[cfg(target_os = "linux")]
fn is_removable_device(device: &udev::Device) -> bool {
    if device
        .attribute_value("removable")
        .and_then(|v| v.to_str())
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return true;
    }
    if device
        .property_value("ID_DRIVE_THUMB")
        .and_then(|v| v.to_str())
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return true;
    }
    if device
        .property_value("ID_DRIVE_FLASH_SD")
        .and_then(|v| v.to_str())
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return true;
    }
    if device
        .property_value("ID_DRIVE_FLASH")
        .and_then(|v| v.to_str())
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return true;
    }
    false
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

const SECS_PER_DAY: u64 = 86_400;
const SECS_PER_HOUR: u64 = 3_600;

/// True if a "time to back up" reminder should fire now: the drive has backed up before
/// but not in `reminder_days`, and we haven't reminded about it in the last 24h.
/// Never backed up (no last_backup) or reminders off (reminder_days == 0) => never due.
pub(crate) fn reminder_due(
    now: u64,
    last_backup: Option<u64>,
    reminder_days: u32,
    last_reminded: Option<u64>,
) -> bool {
    if reminder_days == 0 {
        return false;
    }
    let Some(last_backup) = last_backup else {
        return false;
    };
    if now.saturating_sub(last_backup) < reminder_days as u64 * SECS_PER_DAY {
        return false;
    }
    match last_reminded {
        Some(last) => now.saturating_sub(last) >= SECS_PER_DAY,
        None => true,
    }
}

/// True if a periodic backup is due for a drive that's currently plugged in:
/// interval is on and the last backup (or never having backed up) is older than the interval.
pub(crate) fn interval_due(now: u64, last_backup: Option<u64>, interval_hours: u32) -> bool {
    if interval_hours == 0 {
        return false;
    }
    match last_backup {
        Some(last) => now.saturating_sub(last) >= interval_hours as u64 * SECS_PER_HOUR,
        None => true,
    }
}

/// (free_bytes, total_bytes) for the filesystem mounted at or containing `mount_path`, if found.
pub(crate) fn disk_space_for_mount(mount_path: &Path) -> Option<(u64, u64)> {
    use sysinfo::Disks;
    let canon = std::fs::canonicalize(mount_path).ok();
    let target = canon.as_deref().unwrap_or(mount_path);
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        // Exact mount only: a prefix match would report the parent disk's space.
        .find(|disk| disk.mount_point() == target)
        .map(|disk| (disk.available_space(), disk.total_space()))
}

/// Checks every trusted drive once: reminds about ones that are overdue and disconnected,
/// and starts a backup for the connected one if the plugged-in backup interval is due.
/// Run hourly from `run()`.
pub(crate) async fn run_periodic_checks(state: SharedState) {
    loop {
        sleep(Duration::from_secs(SECS_PER_HOUR)).await;
        check_reminders_and_intervals(&state).await;
    }
}

async fn check_reminders_and_intervals(state: &SharedState) {
    let now = now_epoch();
    let (config, drive_status) = {
        let guard = state.read().await;
        (guard.config.clone(), guard.drive_status.clone())
    };
    let mount_path = drive_status.mount_path.clone();

    for (drive_id, drive) in &config.trusted_drives {
        let is_connected = drive_status.has_instance(drive_id) && mount_path.is_some();
        if is_connected {
            if let Some(mount) = &mount_path {
                if interval_due(
                    now,
                    drive.last_backup_epoch,
                    drive.options.backup_interval_hours,
                ) {
                    start_backup_if_eligible(state, drive_id, Path::new(mount)).await;
                }
            }
            continue;
        }
        let last_reminded = { state.read().await.reminder_last_sent.get(drive_id).copied() };
        if reminder_due(
            now,
            drive.last_backup_epoch,
            drive.options.reminder_days,
            last_reminded,
        ) {
            let label = drive.label.clone().unwrap_or_else(|| "drive".to_string());
            let days = drive
                .last_backup_epoch
                .map(|last| now.saturating_sub(last) / SECS_PER_DAY)
                .unwrap_or(0);
            crate::notifications::notify_backup_reminder(&label, days);
            state
                .write()
                .await
                .reminder_last_sent
                .insert(drive_id.clone(), now);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod add_filter_tests {
    use super::handle_on_add;

    #[test]
    fn partitioned_disk_skipped_others_handled() {
        assert!(!handle_on_add("disk", true, true));
        assert!(handle_on_add("disk", true, false));
        assert!(handle_on_add("disk", false, false));
        assert!(handle_on_add("partition", false, false));
    }
}

#[cfg(test)]
mod unknown_backup_tests {
    use super::*;
    use crate::config::{AgentConfig, TrustedDrive};

    fn known(drive_id: &str) -> TrustedDrive {
        serde_json::from_value(serde_json::json!({
            "drive_id": drive_id, "label": "D", "repository_path": ".aegis/repo",
            "repository_id": null, "last_seen_epoch": null
        }))
        .unwrap()
    }

    #[test]
    fn counts_only_backups_this_computer_does_not_know() {
        let mut marker = DriveMarker::new(None);
        marker.instances = vec!["aa".into(), "bb".into(), "cc".into(), "cc".into()];
        let mut config = AgentConfig::default();
        assert_eq!(unknown_backups(&config, &marker), 3);
        // A backup this computer has on another drive changes nothing here.
        config.trusted_drives.insert("dd".into(), known("ff"));
        assert_eq!(unknown_backups(&config, &marker), 3);
    }

    #[test]
    fn backup_known_here_under_another_drive_id_is_not_counted() {
        let mut marker = DriveMarker::new(None);
        marker.instances = vec!["aa".into(), "bb".into()];
        let mut config = AgentConfig::default();
        // bb is this computer's, recorded for a different drive id (e.g. a copied stick).
        config.trusted_drives.insert("bb".into(), known("other"));
        assert!(trusted_instances(&config, &marker).is_empty());
        assert_eq!(unknown_backups(&config, &marker), 1);
    }

    #[test]
    fn a_drive_this_computer_backs_up_to_asks_nothing() {
        let mut marker = DriveMarker::new(None);
        marker.instances = vec!["aa".into(), "bb".into(), "cc".into()];
        let mut config = AgentConfig::default();
        config
            .trusted_drives
            .insert("bb".into(), known(&marker.drive_id));
        // aa and cc are another computer's, but this drive is already in use here.
        assert_eq!(unknown_backups(&config, &marker), 0);
        assert_eq!(trusted_instances(&config, &marker), vec!["bb".to_string()]);
    }

    #[test]
    fn restore_only_backup_is_never_backed_up_to_on_plug_in() {
        let mut marker = DriveMarker::new(None);
        marker.instances = vec!["aa".into()];
        let mut config = AgentConfig::default();
        config
            .restore_drives
            .insert("aa".into(), known(&marker.drive_id));
        assert!(trusted_instances(&config, &marker).is_empty());
        assert_eq!(unknown_backups(&config, &marker), 1);
        config
            .trusted_drives
            .insert("aa".into(), known(&marker.drive_id));
        assert_eq!(trusted_instances(&config, &marker), vec!["aa".to_string()]);
    }

    #[test]
    fn newer_drive_format_counts_nothing() {
        let mut marker = DriveMarker::new(None);
        marker.drive_format = DRIVE_FORMAT + 1;
        marker.instances = vec!["aa".into()];
        assert_eq!(unknown_backups(&AgentConfig::default(), &marker), 0);
    }
}

#[cfg(test)]
mod reminder_tests {
    use super::*;

    #[test]
    fn reminder_off_never_due() {
        assert!(!reminder_due(1_000_000, Some(0), 0, None));
    }

    #[test]
    fn reminder_not_due_before_threshold() {
        let now = 10 * SECS_PER_DAY;
        // last backup 5 days ago, reminder set to 7 days
        assert!(!reminder_due(now, Some(now - 5 * SECS_PER_DAY), 7, None));
    }

    #[test]
    fn reminder_due_after_threshold_never_reminded() {
        let now = 10 * SECS_PER_DAY;
        assert!(reminder_due(now, Some(now - 8 * SECS_PER_DAY), 7, None));
    }

    #[test]
    fn reminder_never_backed_up_is_skipped() {
        assert!(!reminder_due(10 * SECS_PER_DAY, None, 7, None));
    }

    #[test]
    fn reminder_not_repeated_within_24h() {
        let now = 10 * SECS_PER_DAY;
        let last_backup = Some(now - 8 * SECS_PER_DAY);
        let last_reminded = Some(now - 3600); // 1h ago
        assert!(!reminder_due(now, last_backup, 7, last_reminded));
    }

    #[test]
    fn reminder_repeats_after_24h() {
        let now = 10 * SECS_PER_DAY;
        let last_backup = Some(now - 8 * SECS_PER_DAY);
        let last_reminded = Some(now - SECS_PER_DAY - 1);
        assert!(reminder_due(now, last_backup, 7, last_reminded));
    }

    #[test]
    fn interval_off_never_due() {
        assert!(!interval_due(1_000_000, Some(0), 0));
    }

    #[test]
    fn interval_not_due_before_threshold() {
        let now = 10 * SECS_PER_HOUR;
        assert!(!interval_due(now, Some(now - 2 * SECS_PER_HOUR), 6));
    }

    #[test]
    fn interval_due_after_threshold() {
        let now = 10 * SECS_PER_HOUR;
        assert!(interval_due(now, Some(now - 7 * SECS_PER_HOUR), 6));
    }

    #[test]
    fn interval_due_when_never_backed_up() {
        assert!(interval_due(10 * SECS_PER_HOUR, None, 6));
    }
}
