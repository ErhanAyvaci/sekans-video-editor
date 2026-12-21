//! Embeds the icon and the version details that Windows shows for the program file.

use std::{env, io};

const ICON: &str = "../../assets/brand/sekans.ico";
const TURKISH: u16 = 0x041f;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set_language(TURKISH)
        .set("ProductName", "Sekans")
        // Task Manager shows the description as the program's name.
        .set("FileDescription", "Sekans")
        .set("InternalName", "sekans")
        .set("OriginalFilename", "sekans.exe")
        .compile()
}
