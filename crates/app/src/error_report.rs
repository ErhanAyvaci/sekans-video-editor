//! Makes fatal errors visible: release builds have no console, so the message
//! is written to a text file and opened in Notepad.

use std::{
    any::Any,
    cell::Cell,
    env, fs,
    io::{self, Write},
    panic::{self, AssertUnwindSafe, PanicHookInfo},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Once,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use crate::trial;

const REPORT_FILE: &str = "sekans-hata.txt";

static REPORTER: Reporter = Reporter::new();

thread_local! {
    /// Whether this thread is inside [`catch`].
    static IS_CAUGHT: Cell<bool> = const { Cell::new(false) };
}
/// Number of threads inside [`catch`].
static CATCHING: AtomicUsize = AtomicUsize::new(0);

/// Reports panics to the user in addition to the default stderr output. Those inside [`catch`]
/// are left to its caller.
pub fn install_panic_hook() {
    install_hook(show);
}

fn install_hook(show: impl Fn(&str) + Send + Sync + 'static) {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info: &PanicHookInfo<'_>| {
        if !is_caught() {
            show(&info.to_string());
        }
        default_hook(info);
    }));
}

/// Runs work whose panics the user learns about in another way than through the report. The error
/// is the text of the panic.
pub fn catch<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    CATCHING.fetch_add(1, Ordering::SeqCst);
    let was_caught = IS_CAUGHT.replace(true);
    // What the work leaves behind is dropped with it.
    let result = panic::catch_unwind(AssertUnwindSafe(work));
    IS_CAUGHT.set(was_caught);
    CATCHING.fetch_sub(1, Ordering::SeqCst);
    result.map_err(|panic| panic_text(&*panic))
}

/// The work may use helper threads, and those of the export have no name. All other threads of
/// the application have one.
fn is_caught() -> bool {
    IS_CAUGHT.get() || (CATCHING.load(Ordering::SeqCst) > 0 && thread::current().name().is_none())
}

fn panic_text(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("unknown panic")
        .to_owned()
}

/// Shows a fatal error to the user. Only the first one of the run opens Notepad:
/// later errors are usually consequences of it.
pub fn show(details: &str) {
    REPORTER.report(details, &report_path(), open_in_notepad, &mut io::stderr());
}

struct Reporter {
    first: Once,
}

impl Reporter {
    const fn new() -> Self {
        Self { first: Once::new() }
    }

    /// Saves and opens the first report. Callers on other threads wait for that, so the
    /// program cannot exit with a half-written file.
    fn report(
        &self,
        details: &str,
        path: &Path,
        open: impl FnOnce(&Path) -> io::Result<()>,
        stderr: &mut dyn Write,
    ) {
        let text = report_text(details);
        let mut shown = Ok(());
        self.first
            .call_once(|| shown = fs::write(path, &text).and_then(|()| open(path)));

        // `eprintln!` would panic when stderr is closed, and this runs inside the panic hook.
        let _ = writeln!(stderr, "{text}");
        if let Err(error) = shown {
            let _ = writeln!(stderr, "Hata raporu açılamadı: {error}");
        }
    }
}

fn report_path() -> PathBuf {
    env::temp_dir().join(REPORT_FILE)
}

fn open_in_notepad(path: &Path) -> io::Result<()> {
    if trial::is_in_background() {
        trial::note(&format!("not opened: {}", path.display()));
        return Ok(());
    }
    Command::new("notepad.exe").arg(path).spawn().map(drop)
}

fn report_text(details: &str) -> String {
    format!(
        "Sekans bir sorunla karşılaştı.\n\n\
         Uygulamayı kapatıp yeniden açmayı dene. Sorun sürerse bilgisayarı yeniden başlat \
         ve ekran kartı sürücüsünü güncelle.\n\n\
         Teknik ayrıntı (destek isterken bunu gönder):\n{details}\n"
    )
}

#[cfg(test)]
mod tests {
    use std::{
        process,
        sync::{
            Barrier, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use super::*;

    /// A report file of its own for each test, removed at the end.
    struct TestFile(PathBuf);

    impl TestFile {
        fn new(name: &str) -> Self {
            Self(env::temp_dir().join(format!("sekans-test-{}-{name}.txt", process::id())))
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    struct ClosedStderr;

    impl Write for ClosedStderr {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    /// Fails the test if anything is printed before the report file exists.
    struct ExpectsFile<'a>(&'a Path);

    impl Write for ExpectsFile<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            assert!(self.0.exists(), "printed before the file was saved");
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn panics_of_the_export_do_not_use_up_the_report() {
        static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        // Other tests may panic at the same time.
        install_hook(|text| {
            if text.contains("hook test") {
                SHOWN.lock().unwrap().push(text.to_owned());
            }
        });
        let caught = catch(|| panic!("hook test: export"));
        assert_eq!(caught, Err::<(), _>("hook test: export".to_owned()));
        let helper = catch(|| {
            thread::scope(|scope| {
                let helper = scope.spawn(|| panic!("hook test: helper"));
                helper.join().map_err(panic::resume_unwind).unwrap_or(())
            });
        });
        assert_eq!(helper, Err("hook test: helper".to_owned()));
        assert_eq!(*SHOWN.lock().unwrap(), [""; 0]);

        // Everything else is still reported, also while an export runs.
        let fail = |name: &'static str| {
            let other = thread::Builder::new().name(name.to_owned());
            let other = other.spawn(move || panic!("hook test: {name}")).unwrap();
            assert!(other.join().is_err());
        };
        catch(|| fail("preview")).unwrap();
        fail("after");
        // Not locked any more when an assertion fails, which calls the hook.
        let shown = SHOWN.lock().unwrap().clone();
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown[0].contains("preview") && shown[1].contains("after"));
    }

    #[test]
    fn report_keeps_technical_details() {
        assert!(report_text("adapter not found").contains("adapter not found"));
    }

    #[test]
    fn first_error_is_kept_and_opened_once() {
        let file = TestFile::new("first");
        let reporter = Reporter::new();
        let opened = AtomicUsize::new(0);
        let open = |_: &Path| {
            opened.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let mut printed = Vec::new();
        reporter.report("first failure", &file.0, open, &mut printed);
        reporter.report("second failure", &file.0, open, &mut printed);

        let saved = fs::read_to_string(&file.0).unwrap();
        assert!(saved.contains("first failure") && !saved.contains("second failure"));
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        assert!(
            String::from_utf8(printed)
                .unwrap()
                .contains("second failure")
        );
    }

    #[test]
    fn simultaneous_errors_open_one_complete_report() {
        const THREADS: usize = 16;
        let file = TestFile::new("threads");
        let reporter = Reporter::new();
        let opened = AtomicUsize::new(0);
        let start = Barrier::new(THREADS);
        thread::scope(|scope| {
            for index in 0..THREADS {
                let (file, reporter, opened, start) = (&file, &reporter, &opened, &start);
                scope.spawn(move || {
                    start.wait();
                    let open = |_: &Path| {
                        opened.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    };
                    reporter.report(&format!("error {index}."), &file.0, open, &mut io::sink());
                    // Whoever returns first must already find the finished report.
                    assert!(fs::read_to_string(&file.0).unwrap().ends_with(".\n"));
                });
            }
        });
        assert_eq!(opened.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn file_is_saved_before_anything_is_printed() {
        let file = TestFile::new("order");
        Reporter::new().report("failure", &file.0, |_| Ok(()), &mut ExpectsFile(&file.0));
        assert!(file.0.exists());
    }

    #[test]
    fn closed_stderr_does_not_cause_another_panic() {
        let file = TestFile::new("stderr");
        let cannot_open = |_: &Path| Err(io::ErrorKind::NotFound.into());
        Reporter::new().report("failure", &file.0, cannot_open, &mut ClosedStderr);
        assert!(fs::read_to_string(&file.0).unwrap().contains("failure"));
    }
}
