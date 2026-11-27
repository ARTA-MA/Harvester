use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for file in ["app.rc", "app.manifest", "inspector.ico"] {
        println!("cargo:rerun-if-changed=assets/windows/{file}");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("inspector.res");
    let status = Command::new("rc.exe")
        .current_dir("assets/windows")
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("app.rc")
        .status()
        .expect("The Windows SDK resource compiler rc.exe is required");
    assert!(
        status.success(),
        "Could not compile the application resources"
    );
    println!("cargo:rustc-link-arg-bin=harvester={}", output.display());
    println!("cargo:rustc-link-arg-bin=harvester=/MANIFEST:NO");
}
