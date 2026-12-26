use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=vendor/libprimer3");
    println!("cargo:rerun-if-changed=assets");

    let mut build = cc::Build::new();
    build
        .file("vendor/libprimer3/oligotm.c")
        .file("vendor/libprimer3/thal.c")
        .file("vendor/libprimer3/thal_parameters.c")
        .include("vendor/libprimer3")
        .define("_CRT_SECURE_NO_WARNINGS", None)
        .warnings(false);

    // On x86_64-pc-windows-gnu with UCRT MinGW headers (e.g. rtools42), setjmp.h
    // redirects _setjmp to __intrinsic_setjmpex (UCRT-only), while Rust's GNU
    // target links msvcrt. Use the standard 1-arg setjmp declaration for msvcrt.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "gnu" {
        build.define("USE_NO_MINGW_SETJMP_TWO_ARGS", None);
    }
    build.compile("primer3_thermo");

    // Embed Windows application icon & version metadata (.rsrc)
    if target_os == "windows" && target_env == "gnu" {
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
        let manifest_dir =
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
        let ico_src = manifest_dir.join("assets").join("app.ico");
        let rc_src = manifest_dir.join("assets").join("app.rc");
        if ico_src.exists() && rc_src.exists() {
            // Copy to ASCII OUT_DIR so windres never chokes on non-ASCII paths.
            let ico_dst = out_dir.join("app.ico");
            let rc_dst = out_dir.join("app.rc");
            let obj_dst = out_dir.join("app_res.o");
            std::fs::copy(&ico_src, &ico_dst).expect("copy app.ico to OUT_DIR");
            std::fs::copy(&rc_src, &rc_dst).expect("copy app.rc to OUT_DIR");
            let status = Command::new("windres")
                .current_dir(&out_dir)
                .args(["-O", "coff", "-i", "app.rc", "-o", "app_res.o"])
                .status()
                .expect("failed to execute windres (ensure MinGW windres.exe is on PATH)");
            if !status.success() {
                panic!("windres failed with status: {}", status);
            }
            println!("cargo:rustc-link-arg={}", obj_dst.display());
        }
    }
}
