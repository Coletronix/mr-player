//! Embeds the app icon and product metadata into the Windows executable, builds the 32-bit Windows
//! SafeDisc virtual CD shim (`mrplayer_cd32.dll` + `mrplayer_cd32_run.exe`), and builds the Linux
//! `libmrplayer_cd.so` virtual CD library.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "Mr. Player")
            .set("FileDescription", "Mr. Player — Game Launcher for Mr. Ripper");
        if let Err(error) = resource.compile() {
            println!("cargo::warning=windows icon resource skipped: {error}");
        }
        build_windows_safedisc_shim();
    }
    if target_os == "linux" {
        virtual_cd();
    }
}

/// Builds the 32-bit Windows SafeDisc user-mode compatibility + virtual CD bad-sector shim
/// using Visual Studio's x86 `cl.exe` (installed alongside MSVC Build Tools on Windows & CI).
fn build_windows_safedisc_shim() {
    println!("cargo::rerun-if-changed=src/safedisc_win.c");
    println!("cargo::rerun-if-changed=src/safedisc_run.c");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR set by cargo"));
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set"));
    let dll_out = out_dir.join("mrplayer_cd32.dll");
    let run_out = out_dir.join("mrplayer_cd32_run.exe");
    let win_c = manifest_dir.join("src").join("safedisc_win.c");
    let run_c = manifest_dir.join("src").join("safedisc_run.c");

    let vcvars = find_vcvars32().expect(
        "Could not find Visual Studio vcvars32.bat to build 32-bit SafeDisc virtual CD shim (install VS C++ x86/x64 Build Tools)",
    );

    let obj_dir = out_dir.join("safedisc_obj");
    let _ = std::fs::create_dir_all(&obj_dir);
    let bat_path = obj_dir.join("build_safedisc.cmd");
    let script = format!(
        "@echo off\r\ncall \"{}\" >nul || exit /b 1\r\ncl.exe /nologo /O2 /LD /W3 \"/Fo:{}\\\\\" \"{}\" /link /OUT:\"{}\" /IMPLIB:\"{}\" || exit /b 1\r\ncl.exe /nologo /O2 /W3 \"/Fo:{}\\\\\" \"{}\" /link /SUBSYSTEM:WINDOWS /OUT:\"{}\" || exit /b 1\r\n",
        vcvars.display(),
        obj_dir.display(),
        win_c.display(),
        dll_out.display(),
        obj_dir.join("mrplayer_cd32.lib").display(),
        obj_dir.display(),
        run_c.display(),
        run_out.display(),
    );
    std::fs::write(&bat_path, script).expect("could not write build_safedisc.cmd");
    let status = Command::new("cmd.exe")
        .arg("/C")
        .arg(&bat_path)
        .status()
        .expect("could not invoke cmd.exe to compile 32-bit SafeDisc shim");
    assert!(status.success(), "could not compile src/safedisc_win.c / src/safedisc_run.c");
    assert!(dll_out.is_file(), "mrplayer_cd32.dll was not produced");
    assert!(run_out.is_file(), "mrplayer_cd32_run.exe was not produced");
}

fn find_vcvars32() -> Option<PathBuf> {
    let vswhere = PathBuf::from(
        std::env::var_os("ProgramFiles(x86)").unwrap_or_else(|| r"C:\Program Files (x86)".into()),
    )
    .join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    if vswhere.is_file()
        && let Ok(out) = Command::new(&vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
        && out.status.success()
    {
        let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !root.is_empty() {
            let cand = Path::new(&root).join(r"VC\Auxiliary\Build\vcvars32.bat");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    for year in ["2022", "2019"] {
        for edition in ["Enterprise", "Professional", "Community", "BuildTools"] {
            let cand = PathBuf::from(format!(
                r"C:\Program Files\Microsoft Visual Studio\{year}\{edition}\VC\Auxiliary\Build\vcvars32.bat"
            ));
            if cand.is_file() {
                return Some(cand);
            }
            let cand86 = PathBuf::from(format!(
                r"C:\Program Files (x86)\Microsoft Visual Studio\{year}\{edition}\VC\Auxiliary\Build\vcvars32.bat"
            ));
            if cand86.is_file() {
                return Some(cand86);
            }
        }
    }
    None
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
