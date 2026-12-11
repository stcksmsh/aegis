//! The passphrase sheet saved as a PDF (and printed on macOS) through the system's own web view.
//! The sheet is loaded into a hidden window of its own, so only the sheet is exported, never the
//! app around it. The passphrase in it stays in memory: it is never logged and never written
//! anywhere but the PDF the user chose.

use aegis_agent::i18n::{t, tr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use tauri::http::{Request, Response};
use tauri::webview::{PageLoadEvent, PlatformWebview};
use tauri::{
    AppHandle, Manager, UriSchemeContext, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

/// Each export gets its own window label (prefix + number): a window that is still closing from
/// the last export must not block the next one, nor ever receive its sheet.
const LABEL_PREFIX: &str = "passphrase-sheet";
pub const SCHEME: &str = "aegis-sheet";
/// How long loading the sheet, and then saving it, may take before it counts as failed.
const LIMIT: Duration = Duration::from_secs(30);

/// The sheet waiting for the hidden window to load it, handed over once, and whether an export
/// is running: one at a time, since there is one hidden window.
#[derive(Default)]
pub struct PendingSheet {
    html: Mutex<Option<String>>,
    busy: AtomicBool,
    /// Label of the window of the export that holds the claim.
    label: Mutex<Option<String>>,
    counter: AtomicU64,
}

impl PendingSheet {
    /// The right to run the one export, or None while another one runs.
    fn claim(&self) -> Option<Claim<'_>> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return None;
        }
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let label = format!("{LABEL_PREFIX}-{n}");
        *self.label() = Some(label.clone());
        Some(Claim(self, label))
    }

    fn label(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.label.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `label` is the window of the export running now.
    fn accepts(&self, label: &str) -> bool {
        self.label().as_deref() == Some(label)
    }

    fn html(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.html.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Held while an export runs; letting go drops a sheet nobody loaded and frees the next export.
struct Claim<'a>(&'a PendingSheet, String);

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.html().take();
        self.0.label().take();
        self.0.busy.store(false, Ordering::Release);
    }
}

/// Closes the hidden window when the export that made it ends, however it ends. destroy, not
/// close: closing a window only hides it while the tray icon is there. If it fails the window
/// is already going away.
struct OwnWindow<'a>(&'a AppHandle, &'a str);

impl Drop for OwnWindow<'_> {
    fn drop(&mut self) {
        if let Some(window) = self.0.get_webview_window(self.1) {
            let _ = window.destroy();
        }
    }
}

/// The answer from `rx`, or an error once `limit` has passed without one.
async fn within<T>(
    limit: Option<Duration>,
    rx: oneshot::Receiver<T>,
    what: &str,
) -> Result<T, String> {
    let got = match limit {
        Some(limit) => tokio::time::timeout(limit, rx)
            .await
            .map_err(|_| format!("{what} took too long"))?,
        None => rx.await,
    };
    got.map_err(|_| "the sheet's window closed early".into())
}

/// What to do with the sheet once it is loaded.
enum Job {
    Pdf(PathBuf),
    #[cfg(target_os = "macos")]
    Print,
}

/// Called once with the outcome, on the main thread.
type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

/// "<backup name> passphrase.pdf" with what file names can't hold replaced, so the same default
/// works on every computer; a localized "Backup passphrase.pdf" when no name is left.
fn default_file_name(backup: &str) -> String {
    let name: String = backup
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces; a leading dot hides the file elsewhere.
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let stem = if name.chars().all(|c| c == '-') {
        t("passphrase_pdf_fallback")
    } else {
        tr("passphrase_pdf_name", &[("name", name)])
    };
    format!("{stem}.pdf")
}

/// Serves the pending sheet to the hidden window, once: nothing can read it afterwards.
pub fn serve(
    ctx: UriSchemeContext<'_, tauri::Wry>,
    _request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let sheet = ctx.app_handle().state::<PendingSheet>();
    let html = sheet
        .accepts(ctx.webview_label())
        .then(|| sheet.html().take())
        .flatten();
    match html {
        Some(html) => Response::builder()
            .header(CONTENT_TYPE, "text/html; charset=utf-8")
            // The passphrase is in it: no web view keeps a copy.
            .header(CACHE_CONTROL, "no-store")
            .body(html.into_bytes()),
        None => Response::builder().status(404).body(Vec::new()),
    }
    .unwrap_or_default()
}

/// Asks where to save the sheet, then writes it there as a PDF. Returns the file name saved, or
/// None when the user cancelled; an error carries the file name for the message.
#[tauri::command]
pub async fn save_sheet_pdf(
    app: AppHandle,
    html: String,
    name: String,
) -> Result<Option<String>, String> {
    let (tx, rx) = oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_file_name(default_file_name(&name))
        .add_filter("PDF", &["pdf"]);
    if let Ok(dir) = app.path().document_dir() {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file(move |path| {
        // Fails only when the command was dropped, and then nobody waits for the answer.
        let _ = tx.send(path.and_then(|p| p.into_path().ok()));
    });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let file = path.file_name().map_or_else(
        || path.display().to_string(),
        |f| f.to_string_lossy().into_owned(),
    );
    match render(&app, html, Job::Pdf(path)).await {
        Ok(()) => Ok(Some(file)),
        Err(err) => {
            tracing::warn!("Saving the passphrase sheet as a PDF failed: {err}");
            Err(file)
        }
    }
}

/// Prints the sheet through the system's print panel where the page can't print itself (macOS:
/// its web view ignores window.print()). False: print the page in the app as usual.
#[tauri::command]
pub async fn print_sheet(app: AppHandle, html: String) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        render(&app, html, Job::Print).await?;
        Ok(true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        drop((app, html));
        Ok(false)
    }
}

/// Loads the sheet into a hidden window, runs `job` on it and closes the window again.
async fn render(app: &AppHandle, html: String, job: Job) -> Result<(), String> {
    let state = app.state::<PendingSheet>();
    let Some(claim) = state.claim() else {
        return Err("another sheet is being exported".into());
    };
    *state.html() = Some(html);
    // Custom schemes are served under http://<scheme>.localhost on Windows.
    #[cfg(windows)]
    let url = format!("http://{SCHEME}.localhost/");
    #[cfg(not(windows))]
    let url = format!("{SCHEME}://localhost/");
    let url = url.parse().map_err(|e| format!("{e}"))?;
    // Saving has a time limit; a print panel waits for the user as long as it takes.
    let limit = match &job {
        Job::Pdf(_) => Some(LIMIT),
        #[cfg(target_os = "macos")]
        Job::Print => None,
    };
    let (loaded_tx, loaded_rx) = oneshot::channel();
    let (tx, rx) = oneshot::channel();
    let start = Mutex::new(Some((job, loaded_tx, tx)));
    let _window = OwnWindow(app, &claim.1);
    WebviewWindowBuilder::new(app, &claim.1, WebviewUrl::CustomProtocol(url))
        .visible(false)
        .on_page_load(move |window, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            let Some((job, loaded, tx)) = start.lock().unwrap_or_else(|e| e.into_inner()).take()
            else {
                return;
            };
            // Fails only when render() stopped waiting, and then nobody needs the answer.
            let _ = loaded.send(());
            let done: Done = Box::new(move |result| {
                let _ = tx.send(result);
            });
            let target = window.clone();
            if let Err(err) = window.with_webview(move |webview| run(&target, webview, job, done)) {
                tracing::warn!("Couldn't reach the sheet's web view: {err}");
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    within(Some(LIMIT), loaded_rx, "loading the sheet").await?;
    within(limit, rx, "exporting the sheet").await?
}

#[cfg(target_os = "linux")]
fn run(_window: &WebviewWindow, webview: PlatformWebview, job: Job, done: Done) {
    use gtk::glib;
    use std::cell::Cell;
    use std::rc::Rc;
    use webkit2gtk::{PrintOperation, PrintOperationExt};

    let Job::Pdf(path) = job;
    let uri = match glib::filename_to_uri(&path, None) {
        Ok(uri) => uri,
        Err(err) => return done(Err(err.to_string())),
    };
    // GTK names its file printer in the user's language, and the web view finds the printer by
    // that name: ask GTK's own translations (domain "gtk30") for it.
    let printer = unsafe {
        std::ffi::CStr::from_ptr(glib::ffi::g_dgettext(
            c"gtk30".as_ptr(),
            c"Print to File".as_ptr(),
        ))
    };
    let settings = gtk::PrintSettings::new();
    settings.set_printer(&printer.to_string_lossy());
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_URI, Some(&uri));
    let op = PrintOperation::new(&webview.inner());
    op.set_print_settings(&settings);
    // The paper size the computer's region uses (A4 or Letter).
    op.set_page_setup(&gtk::PageSetup::new());
    let done = Rc::new(Cell::new(Some(done)));
    let failed = done.clone();
    op.connect_failed(move |_, err| {
        if let Some(done) = failed.take() {
            done(Err(err.to_string()));
        }
    });
    op.connect_finished(move |_| {
        if let Some(done) = done.take() {
            done(Ok(()));
        }
    });
    op.print();
}

#[cfg(windows)]
fn run(_window: &WebviewWindow, webview: PlatformWebview, job: Job, done: Done) {
    use std::cell::Cell;
    use std::rc::Rc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Environment6, ICoreWebView2_7,
    };
    use webview2_com::PrintToPdfCompletedHandler;
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IPAPERSIZE};

    let Job::Pdf(path) = job;
    let done = Rc::new(Cell::new(Some(done)));
    let finished = done.clone();
    let started = unsafe {
        (|| -> windows::core::Result<()> {
            let core = webview.controller().CoreWebView2()?;
            let settings = webview
                .environment()
                .cast::<ICoreWebView2Environment6>()?
                .CreatePrintSettings()?;
            // The paper size the computer's region uses: "1" is Letter, A4 otherwise.
            let mut paper = [0u16; 4];
            let letter = GetLocaleInfoEx(PCWSTR::null(), LOCALE_IPAPERSIZE, Some(&mut paper)) > 0
                && paper[..2] == [u16::from(b'1'), 0];
            let (width, height) = if letter { (8.5, 11.0) } else { (8.27, 11.69) };
            settings.SetPageWidth(width)?;
            settings.SetPageHeight(height)?;
            settings.SetShouldPrintBackgrounds(true)?;
            core.cast::<ICoreWebView2_7>()?.PrintToPdf(
                &HSTRING::from(path.as_os_str()),
                &settings,
                &PrintToPdfCompletedHandler::create(Box::new(move |result, saved| {
                    if let Some(done) = finished.take() {
                        done(match result {
                            Ok(()) if saved => Ok(()),
                            Ok(()) => Err("the PDF was not written".into()),
                            Err(err) => Err(err.to_string()),
                        });
                    }
                    Ok(())
                })),
            )
        })()
    };
    if let Err(err) = started {
        if let Some(done) = done.take() {
            done(Err(err.to_string()));
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::Done;
    use objc2::rc::Retained;
    use objc2::runtime::NSObject;
    use objc2::{define_class, msg_send, sel, AllocAnyThread, DefinedClass};
    use objc2_app_kit::NSPrintOperation;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;

    pub struct Ivars {
        done: Cell<Option<Done>>,
        print: bool,
    }

    define_class!(
        // Told by AppKit when the print operation is over.
        #[unsafe(super(NSObject))]
        #[name = "AegisSheetPrintDone"]
        #[ivars = Ivars]
        pub struct PrintDone;

        impl PrintDone {
            #[unsafe(method(printOperationDidRun:success:contextInfo:))]
            fn did_run(&self, _op: &NSPrintOperation, success: bool, _context: *mut c_void) {
                if let Some(done) = self.ivars().done.take() {
                    // A cancelled print panel is not an error.
                    done(if success || self.ivars().print {
                        Ok(())
                    } else {
                        Err("the PDF was not written".into())
                    });
                }
            }
        }
    );

    thread_local! {
        // AppKit doesn't keep the delegate alive while the operation runs.
        static RUNNING: RefCell<Option<Retained<PrintDone>>> = const { RefCell::new(None) };
    }

    pub fn delegate(done: Done, print: bool) -> (Retained<PrintDone>, objc2::runtime::Sel) {
        let this = PrintDone::alloc().set_ivars(Ivars {
            done: Cell::new(Some(done)),
            print,
        });
        let this: Retained<PrintDone> = unsafe { msg_send![super(this), init] };
        RUNNING.with(|r| *r.borrow_mut() = Some(this.clone()));
        (this, sel!(printOperationDidRun:success:contextInfo:))
    }
}

#[cfg(target_os = "macos")]
fn run(window: &WebviewWindow, webview: PlatformWebview, job: Job, done: Done) {
    use objc2_app_kit::{
        NSPrintInfo, NSPrintJobSavingURL, NSPrintSaveJob, NSPrintingPaginationMode, NSWindow,
    };
    use objc2_foundation::{NSRect, NSString, NSURL};
    use objc2_web_kit::WKWebView;

    // The print panel is shown on the app's window; the sheet's own window stays hidden.
    let Some(main) = window
        .app_handle()
        .get_webview_window("main")
        .and_then(|w| w.ns_window().ok())
    else {
        return done(Err("the app's window is not available".into()));
    };
    let print = matches!(job, Job::Print);
    unsafe {
        let wk: &WKWebView = &*webview.inner().cast();
        let main: &NSWindow = &*main.cast();
        // Paper size and margins from the system's defaults (A4 or Letter by region).
        let info = NSPrintInfo::new();
        info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
        info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
        if let Job::Pdf(path) = &job {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            info.setJobDisposition(NSPrintSaveJob);
            info.dictionary().insert(NSPrintJobSavingURL, &url);
        }
        let op = wk.printOperationWithPrintInfo(&info);
        op.setShowsPrintPanel(print);
        op.setShowsProgressPanel(print);
        // Without a frame the web view prints blank pages.
        if let Some(view) = op.view() {
            let paper = info.paperSize();
            view.setFrame(NSRect::new(Default::default(), paper));
        }
        let (delegate, selector) = macos::delegate(done, print);
        op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            main,
            Some(&delegate),
            Some(selector),
            std::ptr::null_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_running_export_gets_the_sheet() {
        let sheet = PendingSheet::default();
        let first = sheet.claim().expect("nothing runs yet");
        let first_label = first.1.clone();
        assert!(sheet.accepts(&first_label));
        drop(first);
        assert!(!sheet.accepts(&first_label), "nothing runs now");
        let second = sheet.claim().expect("the next export may run");
        assert!(sheet.accepts(&second.1));
        assert_ne!(second.1, first_label);
        assert!(!sheet.accepts(&first_label), "the old window gets nothing");
        assert!(!sheet.accepts("main"));
        assert!(!sheet.accepts(LABEL_PREFIX), "a fixed label is refused");
    }

    #[test]
    fn one_export_at_a_time() {
        let sheet = PendingSheet::default();
        let first = sheet.claim().expect("nothing runs yet");
        *sheet.html() = Some("sheet".into());
        assert!(sheet.claim().is_none(), "a second export waits its turn");
        drop(first);
        assert!(
            sheet.html().is_none(),
            "an unloaded sheet doesn't stay behind"
        );
        assert!(sheet.claim().is_some(), "the next export may run");
    }

    #[test]
    fn waiting_gives_up_after_the_limit() {
        tauri::async_runtime::block_on(async {
            let (_tx, rx) = oneshot::channel::<()>();
            let waited = within(Some(Duration::from_millis(10)), rx, "loading the sheet").await;
            assert_eq!(waited, Err("loading the sheet took too long".into()));
            let (tx, rx) = oneshot::channel();
            tx.send(7).unwrap();
            assert_eq!(within(Some(LIMIT), rx, "x").await, Ok(7));
        });
    }

    #[test]
    fn default_file_name_is_safe_everywhere() {
        assert_eq!(
            default_file_name("Ana's laptop: 2/3 <work>?"),
            format!(
                "{}.pdf",
                tr(
                    "passphrase_pdf_name",
                    &[("name", "Ana's laptop- 2-3 -work--")]
                )
            )
        );
        assert_eq!(
            default_file_name(r#" a\b*c"d|e. "#),
            format!(
                "{}.pdf",
                tr("passphrase_pdf_name", &[("name", "a-b-c-d-e")])
            )
        );
        let fallback = format!("{}.pdf", t("passphrase_pdf_fallback"));
        assert_eq!(default_file_name(""), fallback);
        assert_eq!(default_file_name(" ... "), fallback);
        assert_eq!(default_file_name("///"), fallback);
        assert!(
            !fallback.starts_with("passphrase_pdf"),
            "fallback is translated text"
        );
    }
}
