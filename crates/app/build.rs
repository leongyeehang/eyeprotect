//! Windows settings: the logo, the manifest, and libraries loaded only when first used.
use std::env;

fn main() {
    println!("cargo:rerun-if-changed=windows.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/eyeprotect.ico");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let folder = env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}\\windows.manifest");
    // The background app never needs these, so it should not carry them in memory.
    for library in ["comctl32", "comdlg32", "dwmapi", "ole32", "version", "winhttp", "bcrypt"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{library}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rustc-link-arg-bins=/IGNORE:4199"); // a library nothing imported
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/eyeprotect.ico")
        .set("FileDescription", "eyeprotect")
        .compile_for("eyeprotect")
        .expect("could not add the logo");
}
