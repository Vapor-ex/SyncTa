//! Embeds the app icon and version details into syncta.exe on Windows builds.
//! The icon is regenerated with `python tools/make-icons.py`.

fn main() {
    println!("cargo:rerun-if-changed=assets/syncta.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/syncta.ico")
        .set("ProductName", "Syncta")
        // Windows shows FileDescription as the app name in notifications, so keep it short.
        .set("FileDescription", "Syncta")
        .set(
            "Comments",
            "Files and clipboard between Windows and iPhone, iPad and Mac",
        )
        .set("LegalCopyright", "MIT License, Vapor-ex");
    if let Err(e) = res.compile() {
        panic!("failed to embed the Windows icon: {e}");
    }
}
