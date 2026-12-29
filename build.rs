//! Puts the icon in the program file, where Explorer, the taskbar and shortcuts look for it.

const ICON: &str = "assets/icon/icon.ico";

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed={ICON}");
    winresource::WindowsResource::new().set_icon(ICON).set("ProductName", "Toolkit").compile()
}
