//! Embeds assets/icon.ico as the executable's icon (resource 1) on Windows.
//! Uses the Windows SDK's rc.exe directly, so no extra crate is needed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ICON_RESOURCE_ID: u16 = 1;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("icon.ico");
    let script = out.join("app.rc");
    let resource = out.join("app.res");
    let icon_path = icon.display().to_string().replace('\\', "\\\\");
    fs::write(&script, format!("{ICON_RESOURCE_ID} ICON \"{icon_path}\"\n")).unwrap();

    let Some(compiler) = resource_compiler() else {
        println!("cargo:warning=rc.exe not found; building without an embedded icon");
        return;
    };
    let status = Command::new(compiler).arg("/nologo").arg("/fo").arg(&resource).arg(&script).status();
    match status {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg-bins={}", resource.display()),
        _ => println!("cargo:warning=rc.exe failed; building without an embedded icon"),
    }
}

/// rc.exe from PATH (a developer shell), else the newest x64 one in the Windows 10/11 SDK.
fn resource_compiler() -> Option<PathBuf> {
    let on_path = env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join("rc.exe"))
        .find(|candidate| candidate.is_file());
    on_path.or_else(|| {
        let kits = Path::new(&env::var("ProgramFiles(x86)").ok()?).join("Windows Kits").join("10").join("bin");
        let mut versions: Vec<PathBuf> = fs::read_dir(kits).ok()?.flatten().map(|entry| entry.path().join("x64").join("rc.exe")).collect();
        versions.retain(|candidate| candidate.is_file());
        versions.sort();
        versions.pop()
    })
}
