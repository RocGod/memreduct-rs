use std::{env, process::Command};
fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let lib = format!("{out}/libicon.a");
    let ok = Command::new("windres").args(["--target=pe-x86-64", "icon.rc", "-O", "coff", "-o", &format!("{out}/icon.o")]).status().unwrap().success()
        && Command::new("ar").args(["crs", &lib, &format!("{out}/icon.o")]).status().unwrap().success();
    assert!(ok, "windres/ar failed");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static:+whole-archive=icon");
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=icon/icon.ico");
}
