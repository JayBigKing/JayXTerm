fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/fonts/pingfang.c");
        cc::Build::new()
            .file("src/fonts/pingfang.c")
            .compile("pingfang");
        println!("cargo:rustc-link-lib=framework=CoreText");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        return;
    }
    println!("cargo:rerun-if-changed=../native/drag-out.cpp");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Vendored OpenSSL does not ship its build-time PDB alongside static libs.
    // This affects stepping into OpenSSL, not executable symbols or linking.
    println!("cargo:rustc-link-arg=/IGNORE:4099");
    let target = std::env::var("TARGET").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let source = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .parent()
        .unwrap()
        .join("native/drag-out.cpp");
    let tool = cc::windows_registry::find_tool(&target, "cl.exe")
        .expect("Visual Studio C++ build tools are required");
    let mut command = tool.to_command();
    command
        .current_dir(&out)
        .args(["/nologo", "/std:c++17", "/EHsc", "/O2", "/MT", "/DNOMINMAX"])
        .arg(source)
        .args([
            "/Fe:jayxterm-drag.exe",
            "/Fo:drag-out.obj",
            "/link",
            "ole32.lib",
            "shlwapi.lib",
            "shell32.lib",
            "crypt32.lib",
            "uuid.lib",
            "user32.lib",
        ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command
        .output()
        .expect("Could not start native drag helper compiler");
    assert!(
        output.status.success(),
        "Native drag helper build failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // Cargo may use either build/<crate>-<hash>/out or build/<crate>/<hash>/out.
    // The drag helper belongs beside the application in the profile directory.
    let profile = out
        .ancestors()
        .find(|dir| dir.ends_with("build"))
        .and_then(std::path::Path::parent)
        .expect("Cargo OUT_DIR must be under the profile's build directory");
    std::fs::copy(
        out.join("jayxterm-drag.exe"),
        profile.join("jayxterm-drag.exe"),
    )
    .unwrap();
}
