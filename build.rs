//! Puts the Frith logo into the Windows program, where Explorer, Start search, shortcuts
//! and the taskbar read it.
fn main() {
    println!("cargo:rerun-if-changed=icon/frith.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("icon/frith.ico");
    let rc = out.join("icon.rc");
    std::fs::write(
        &rc,
        format!(
            "1 ICON \"{}\"\n",
            ico.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    // shortcut: needs windres, which comes with the GNU Windows toolchain this builds with.
    let obj = out.join("icon.o");
    let ok = std::process::Command::new("windres")
        .args(["-O", "coff", "-i"])
        .arg(&rc)
        .arg("-o")
        .arg(&obj)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "windres could not build the program icon");
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}
