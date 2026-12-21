//! Makes fatal errors visible: release builds have no console, so the message
//! is written to a text file and opened in Notepad.

use std::{
    env, fs,
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
    process::Command,
    sync::Once,
};

const REPORT_FILE: &str = "sekans-hata.txt";

static REPORTER: Reporter = Reporter::new();

/// Reports panics to the user in addition to the default stderr output.
pub fn install_panic_hook() {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        show(&info.to_string());
        default_hook(info);
    }));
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
            Barrier,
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
