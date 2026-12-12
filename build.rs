//! The exe's resources: the manifest it has always carried, and now its icon.
//!
//! Windows takes an application's icon from its resources, not from anything
//! the program draws, so the mark has to be compiled in as an .ico resource.
//! Both live in app.rc, so one windres pass embeds them together and the icon
//! can never replace the manifest. This runs on the Windows target only; a
//! build for any other platform (the tests) skips it entirely.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=res/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon64.rgba");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("app_resources.o");
    let tool = ["x86_64-w64-mingw32-windres", "windres"]
        .iter()
        .find(|t| Command::new(t).arg("--version").output().is_ok())
        .copied()
        .unwrap_or_else(|| {
            panic!("no windres on PATH: the exe would ship with the blank icon")
        });
    let status = Command::new(tool)
        .args(["app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .expect("windres could not be started");
    if !status.success() {
        panic!("windres failed: the exe would ship with the blank icon");
    }
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
