//! Embeds the app icon and product metadata into the Windows executable, and builds the library
//! that gives Wine a CD drive on Linux.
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
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        virtual_cd();
    }
}

/// Wine needs this as a file of its own to preload, so it cannot simply be part of the program.
fn virtual_cd() {
    println!("cargo::rerun-if-changed=src/virtual_cd.rs");
    let var = |name: &str| std::env::var(name).expect("set by cargo");
    let library = std::path::Path::new(&var("OUT_DIR")).join("libmrplayer_cd.so");
    let mut rustc = std::process::Command::new(var("RUSTC"));
    rustc.args(["--edition=2024", "--crate-type=cdylib", "--crate-name=mrplayer_cd", "-O", "-Cpanic=abort", "-Cstrip=symbols"]);
    if let Ok(linker) = std::env::var("RUSTC_LINKER") {
        rustc.arg(format!("-Clinker={linker}"));
    }
    let built = rustc.args(["--target", &var("TARGET"), "src/virtual_cd.rs", "-o"]).arg(&library).status();
    assert!(built.is_ok_and(|status| status.success()), "could not build src/virtual_cd.rs");
}
