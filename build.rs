//! Puts the icon in the program file, where Explorer, the taskbar and shortcuts look for it.

const ICON: &str = "assets/icon/icon.ico";
/// The same as in `src/lib.rs`, which can't be used while building.
const NAME: &str = "Rustic PDF";

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed={ICON}");
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set("ProductName", NAME)
        // Task Manager shows this one.
        .set("FileDescription", NAME)
        .compile()
}
