use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_windres() -> Option<PathBuf> {
    if Command::new("windres.exe")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("windres.exe"));
    }
    for cand in [
        r"C:\QMK_MSYS\mingw64\bin\windres.exe",
        r"C:\msys64\mingw64\bin\windres.exe",
        r"C:\mingw64\bin\windres.exe",
    ] {
        let p = Path::new(cand);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .is_ok()
    {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let cand = dir.join("x64").join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/cake_cursor.rc");
    println!("cargo:rerun-if-changed=assets/cake_cursor.ico");
    println!("cargo:rerun-if-changed=assets/cake_cursor.manifest");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let rc_path = assets_dir.join("cake_cursor.rc");
    let ico_path = assets_dir.join("cake_cursor.ico");
    if !rc_path.is_file() || !ico_path.is_file() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    if target_env == "msvc" {
        let Some(rc_exe) = find_msvc_rc() else {
            println!("cargo:warning=rc.exe not found; skipping Windows resource embedding");
            return;
        };
        let res_file = out_dir.join("cake_cursor.res");
        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/I")
            .arg(&assets_dir)
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_path)
            .status();
        match status {
            Ok(s) if s.success() && res_file.is_file() => {
                println!("cargo:rustc-link-arg-bin=CakeCursor={}", res_file.display());
                println!("cargo:rustc-link-arg-bin=CakeEditor={}", res_file.display());
            }
            Ok(s) => panic!("rc.exe failed with status {s}"),
            Err(e) => panic!("failed to execute rc.exe ({}): {e}", rc_exe.display()),
        }
        return;
    }

    let Some(windres) = find_windres() else {
        println!("cargo:warning=windres.exe not found; skipping Windows icon embedding");
        return;
    };

    let res_obj = out_dir.join("cake_cursor_res.o");
    let status = Command::new(&windres)
        .arg("-I")
        .arg(&assets_dir)
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_obj)
        .status();

    match status {
        Ok(s) if s.success() && res_obj.is_file() => {
            println!("cargo:rustc-link-arg-bin=CakeCursor={}", res_obj.display());
            println!("cargo:rustc-link-arg-bin=CakeEditor={}", res_obj.display());
        }
        Ok(s) => {
            panic!("windres failed with status {s}");
        }
        Err(e) => {
            panic!("failed to execute windres ({}): {e}", windres.display());
        }
    }
}
