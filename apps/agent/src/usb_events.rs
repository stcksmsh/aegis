//! Wakes the macOS/Windows drive watcher as soon as the operating system reports a disk
//! or volume arriving or leaving, so it does not have to wait for its next slow rescan.
//! The events only say "something changed"; the watcher's rescan decides what was added
//! or removed.

#[cfg(not(target_os = "linux"))]
use std::sync::{Arc, OnceLock};
use tokio::sync::Notify;
use tokio::time::{sleep, Duration, Instant};
use tracing::debug;

/// Rescan interval with no drive event pending; also the fallback when events are unavailable.
#[cfg(not(target_os = "linux"))]
const SLOW: Duration = Duration::from_secs(3);
/// Rescan interval right after a drive event: Windows assigns the drive letter and macOS
/// mounts the volume a moment after the device itself appears.
#[cfg(not(target_os = "linux"))]
const FAST: Duration = Duration::from_millis(100);
/// How long to keep rescanning fast after an event before falling back to `SLOW`.
#[cfg(not(target_os = "linux"))]
const FAST_WINDOW: Duration = Duration::from_secs(5);

/// Decides when the watcher rescans: on every OS drive event at once, then every `fast`
/// until the set of drives changes or `window` ends, otherwise every `slow`.
pub(crate) struct RescanTimer {
    slow: Duration,
    fast: Duration,
    window: Duration,
    fast_until: Option<Instant>,
}

impl RescanTimer {
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn new() -> Self {
        Self::with(SLOW, FAST, FAST_WINDOW)
    }

    fn with(slow: Duration, fast: Duration, window: Duration) -> Self {
        Self {
            slow,
            fast,
            window,
            fast_until: None,
        }
    }

    /// Returns when the next rescan is due. Several events arriving together collapse into
    /// one wake because `Notify` keeps at most one pending permit.
    pub(crate) async fn wait(&mut self, wake: &Notify) {
        let delay = match self.fast_until {
            Some(until) if Instant::now() < until => self.fast,
            _ => {
                self.fast_until = None;
                self.slow
            }
        };
        tokio::select! {
            _ = sleep(delay) => {}
            _ = wake.notified() => {
                debug!("drive event: rescanning");
                self.fast_until = Some(Instant::now() + self.window);
            }
        }
    }

    /// The rescan found a change: the event has been accounted for, so stop rescanning fast.
    pub(crate) fn settled(&mut self) {
        self.fast_until = None;
    }
}

/// Where the OS callbacks deliver their wake-ups. Callbacks run on OS-owned threads and
/// take no context pointer, so the target lives here.
#[cfg(not(target_os = "linux"))]
static WAKE: OnceLock<Arc<Notify>> = OnceLock::new();

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn wake() {
    if let Some(notify) = WAKE.get() {
        notify.notify_one();
    }
}

/// Subscribes to the operating system's drive arrival and removal events; each one wakes
/// `notify`. Returns an error if the subscription could not be set up; the caller then
/// relies on the slow rescan alone.
#[cfg(not(target_os = "linux"))]
pub(crate) fn subscribe(notify: Arc<Notify>) -> anyhow::Result<()> {
    if WAKE.set(notify).is_err() {
        anyhow::bail!("drive events already subscribed");
    }
    os::subscribe()
}

#[cfg(target_os = "windows")]
mod os {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Register_Notification, CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
        CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CR_SUCCESS, HCMNOTIFICATION,
    };
    use windows_sys::Win32::System::Ioctl::GUID_DEVINTERFACE_VOLUME;

    /// Called on a system thread pool thread for every volume interface arriving or leaving.
    extern "system" fn on_volume_event(
        _notify: HCMNOTIFICATION,
        _context: *const core::ffi::c_void,
        _action: CM_NOTIFY_ACTION,
        _data: *const CM_NOTIFY_EVENT_DATA,
        _size: u32,
    ) -> u32 {
        super::wake();
        0
    }

    pub(super) fn subscribe() -> anyhow::Result<()> {
        let mut filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            ..Default::default()
        };
        filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_VOLUME;
        let mut handle: HCMNOTIFICATION = std::ptr::null_mut();
        // SAFETY: `filter` is a fully initialised CM_NOTIFY_FILTER with its size set, the
        // callback matches PCM_NOTIFY_CALLBACK and ignores its context (null), and `handle`
        // is a valid out pointer. The handle is never unregistered: the subscription lasts
        // for the life of the agent.
        let result = unsafe {
            CM_Register_Notification(
                &filter,
                std::ptr::null(),
                Some(on_volume_event),
                &mut handle,
            )
        };
        if result != CR_SUCCESS {
            anyhow::bail!("CM_Register_Notification failed: {result}");
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod os {
    use std::ffi::c_void;

    type CFTypeRef = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: CFTypeRef;
        fn CFRunLoopGetCurrent() -> CFTypeRef;
        fn CFRunLoopRun();
    }

    #[link(name = "DiskArbitration", kind = "framework")]
    extern "C" {
        static kDADiskDescriptionWatchVolumePath: CFTypeRef;
        fn DASessionCreate(allocator: CFTypeRef) -> CFTypeRef;
        fn DARegisterDiskAppearedCallback(
            session: CFTypeRef,
            matching: CFTypeRef,
            callback: extern "C" fn(CFTypeRef, *mut c_void),
            context: *mut c_void,
        );
        fn DARegisterDiskDisappearedCallback(
            session: CFTypeRef,
            matching: CFTypeRef,
            callback: extern "C" fn(CFTypeRef, *mut c_void),
            context: *mut c_void,
        );
        fn DARegisterDiskDescriptionChangedCallback(
            session: CFTypeRef,
            matching: CFTypeRef,
            watch: CFTypeRef,
            callback: extern "C" fn(CFTypeRef, CFTypeRef, *mut c_void),
            context: *mut c_void,
        );
        fn DASessionScheduleWithRunLoop(session: CFTypeRef, run_loop: CFTypeRef, mode: CFTypeRef);
    }

    extern "C" fn on_disk(_disk: CFTypeRef, _context: *mut c_void) {
        super::wake();
    }

    /// Fires when a volume is mounted or unmounted (its mount path changes).
    extern "C" fn on_volume_path(_disk: CFTypeRef, _keys: CFTypeRef, _context: *mut c_void) {
        super::wake();
    }

    pub(super) fn subscribe() -> anyhow::Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("aegis-drive-events".into())
            .spawn(move || {
                // SAFETY: a null allocator selects the default CoreFoundation allocator.
                let session = unsafe { DASessionCreate(std::ptr::null()) };
                if session.is_null() {
                    // Dropping `tx` unsent tells subscribe() that setup failed.
                    return;
                }
                // SAFETY: `session` is a valid, never-released DASession; a null match
                // dictionary means all disks; the callbacks have the signatures
                // DiskArbitration expects and ignore their null context;
                // kDADiskDescriptionWatchVolumePath is a framework-owned constant array.
                // The session is scheduled on this thread's run loop, which then runs forever.
                unsafe {
                    DARegisterDiskAppearedCallback(
                        session,
                        std::ptr::null(),
                        on_disk,
                        std::ptr::null_mut(),
                    );
                    DARegisterDiskDisappearedCallback(
                        session,
                        std::ptr::null(),
                        on_disk,
                        std::ptr::null_mut(),
                    );
                    DARegisterDiskDescriptionChangedCallback(
                        session,
                        std::ptr::null(),
                        kDADiskDescriptionWatchVolumePath,
                        on_volume_path,
                        std::ptr::null_mut(),
                    );
                    DASessionScheduleWithRunLoop(
                        session,
                        CFRunLoopGetCurrent(),
                        kCFRunLoopDefaultMode,
                    );
                }
                if tx.send(()).is_err() {
                    return;
                }
                // SAFETY: runs this thread's run loop, which delivers the callbacks above.
                unsafe { CFRunLoopRun() };
            })?;
        rx.recv()
            .map_err(|_| anyhow::anyhow!("DASessionCreate returned null"))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod os {
    pub(super) fn subscribe() -> anyhow::Result<()> {
        anyhow::bail!("drive events are not available on this platform")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer() -> RescanTimer {
        RescanTimer::with(
            Duration::from_secs(30),
            Duration::from_millis(20),
            Duration::from_millis(200),
        )
    }

    #[tokio::test]
    async fn wake_rescans_at_once() {
        let wake = Notify::new();
        let mut timer = timer();
        wake.notify_one();
        let start = Instant::now();
        tokio::time::timeout(Duration::from_secs(1), timer.wait(&wake))
            .await
            .expect("a wake must trigger a rescan without waiting for the slow tick");
        assert!(start.elapsed() < Duration::from_millis(100));
    }

    #[tokio::test]
    async fn fast_rescans_after_wake_until_window_ends() {
        let wake = Notify::new();
        let mut timer = timer();
        wake.notify_one();
        timer.wait(&wake).await;
        // Inside the window: rescans every `fast`.
        tokio::time::timeout(Duration::from_millis(150), timer.wait(&wake))
            .await
            .expect("fast rescan inside the window");
        sleep(Duration::from_millis(250)).await;
        // Window over: back to the slow tick.
        assert!(
            tokio::time::timeout(Duration::from_millis(100), timer.wait(&wake))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn settled_returns_to_slow_tick() {
        let wake = Notify::new();
        let mut timer = timer();
        wake.notify_one();
        timer.wait(&wake).await;
        timer.settled();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), timer.wait(&wake))
                .await
                .is_err()
        );
    }

    /// With no events at all (subscription failed), rescans still happen on the slow tick.
    #[tokio::test]
    async fn slow_tick_without_events() {
        let wake = Notify::new();
        let mut timer = RescanTimer::with(
            Duration::from_millis(50),
            Duration::from_millis(10),
            Duration::from_millis(100),
        );
        tokio::time::timeout(Duration::from_secs(1), timer.wait(&wake))
            .await
            .expect("slow tick must fire without events");
    }
}
