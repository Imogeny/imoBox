use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/imobox.rc");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "gnu" {
        let obj_path = out_dir.join("imobox_icon.o");
        // Run from assets_dir with bare filename so paths containing '&' never confuse windres/cpp
        let status = Command::new("windres")
            .current_dir(&assets_dir)
            .args(["imobox.rc", "-O", "coff", "-o"])
            .arg(&obj_path)
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg={}", obj_path.display());
            }
            Ok(s) => {
                panic!("windres failed with status {s} while embedding Windows app icon");
            }
            Err(e) => {
                println!("cargo:warning=windres not found ({e}); EXE icon skipped");
            }
        }
    } else if target_env == "msvc" {
        let res_path = out_dir.join("imobox_icon.res");
        let status = Command::new("rc.exe")
            .current_dir(&assets_dir)
            .arg("/fo")
            .arg(&res_path)
            .arg("imobox.rc")
            .status();

        if let Ok(s) = status {
            if s.success() {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
        }
    }
}
