//! `cargo fmt` does not find modules that a macro declares, so the style files are checked here.

use std::path::Path;
use std::process::Command;

#[test]
fn the_style_files_are_formatted() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let files = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let run = Command::new("rustfmt")
        .args(["--check", "--edition", "2024"])
        .args(files.filter(|file| file.extension().is_some_and(|end| end == "rs")))
        .output();
    // Not every machine that runs the tests has it.
    let Ok(output) = run else { return };
    assert!(
        output.status.success(),
        "run: rustfmt --edition 2024 crates/styles/src/*.rs\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}
