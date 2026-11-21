//! Build script to embed Windows PE application icon.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=icon.ico");

    let out_dir = match env::var("OUT_DIR") {
        Ok(d) => PathBuf::from(d),
        Err(_) => return,
    };
    let res_o = out_dir.join("resources.o");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let rc_file = manifest_dir.join("resources.rc");

    // Check for target-specific windres or default windres
    let target = env::var("TARGET").unwrap_or_default();
    let windres_candidates = if target.starts_with("x86_64") {
        vec!["x86_64-w64-mingw32-windres", "windres"]
    } else if target.starts_with("i686") {
        vec!["i686-w64-mingw32-windres", "windres"]
    } else {
        vec!["windres", "x86_64-w64-mingw32-windres"]
    };

    let mut compiled = false;
    for cmd in windres_candidates {
        let status = Command::new(cmd)
            .current_dir(&manifest_dir)
            .arg(&rc_file)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_o)
            .status();

        if let Ok(s) = status {
            if s.success() {
                compiled = true;
                break;
            }
        }
    }

    if compiled {
        println!("cargo:rustc-link-arg={}", res_o.display());
    }
}
