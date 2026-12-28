//! Embeds the app icon and product metadata into the Windows executable.
fn main() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "Mr. Player")
            .set("FileDescription", "Mr. Player — Game Launcher for Mr. Ripper");
        if let Err(error) = resource.compile() {
            println!("cargo::warning=windows icon resource skipped: {error}");
        }
    }
}
