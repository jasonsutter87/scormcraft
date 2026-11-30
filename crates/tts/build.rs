//! ONNX Runtime's prebuilt macOS library carries a Core ML provider that
//! refers to Core ML classes, so the final link must name the framework even
//! though SCORMCraft only runs on the CPU. It also checks the macOS version with
//! `__isPlatformVersionAtLeast`, which lives in clang's runtime library; an
//! optimised (LTO) link doesn't pull that in by itself, so it is named too.

use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rustc-link-lib=framework=CoreML");
    let resources = Command::new("xcrun").args(["clang", "-print-resource-dir"]).output();
    if let Ok(out) = resources.and_then(|o| if o.status.success() { Ok(o) } else { Err(std::io::Error::other("xcrun failed")) }) {
        let dir = format!("{}/lib/darwin", String::from_utf8_lossy(&out.stdout).trim());
        if std::path::Path::new(&dir).join("libclang_rt.osx.a").exists() {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
}
