//! ONNX Runtime's prebuilt macOS library carries a Core ML provider that
//! refers to Core ML classes, so the final link must name the framework even
//! though Podium only runs on the CPU.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-lib=framework=CoreML");
    }
}
