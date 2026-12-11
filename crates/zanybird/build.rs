use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    // The executable loads the bridge and Ladybird's libraries from the Ladybird build. So the rpath must point there.
    println!("cargo:rerun-if-env-changed=DEP_ZANYBIRD_BRIDGE_LIB_DIR");
    if let Ok(library_dir) = std::env::var("DEP_ZANYBIRD_BRIDGE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{library_dir}");
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());

    // The executable runs outside an app bundle. So it carries the Info.plist that gives macOS the application name.
    let info_plist = manifest_dir.join("Info.plist");
    println!("cargo:rerun-if-changed={}", info_plist.display());
    println!(
        "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        info_plist.display()
    );

    let icon = manifest_dir.join("../../icons/zanybird.icon");
    println!("cargo:rerun-if-changed={}", icon.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    render_app_icon(&icon, &out_dir.join("zanybird.icns"));
}

/// An app outside a bundle has no asset catalog for macOS to render the icon from, and `actool`'s `.icns` stops at
/// 256 pixels. So `ictool` renders each size, and the app sets the result as its icon when it starts.
fn render_app_icon(icon: &Path, icns: &Path) {
    let developer_dir = Command::new("xcode-select")
        .arg("-p")
        .output()
        .expect("run xcode-select");
    let developer_dir = PathBuf::from(String::from_utf8(developer_dir.stdout).unwrap().trim());
    let ictool =
        developer_dir.join("../Applications/Icon Composer.app/Contents/Executables/ictool");
    assert!(
        ictool.exists(),
        "{} is missing. Rendering the app icon needs Xcode 26 or newer.",
        ictool.display()
    );

    let iconset = icns.with_extension("iconset");
    let _ = std::fs::remove_dir_all(&iconset);
    std::fs::create_dir_all(&iconset).unwrap();
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let suffix = if scale == 2 { "@2x" } else { "" };
            let png = iconset.join(format!("icon_{size}x{size}{suffix}.png"));
            let status = Command::new(&ictool)
                .arg(icon)
                .args(["--export-image", "--output-file"])
                .arg(&png)
                .args(["--platform", "macOS", "--rendition", "Default"])
                .args(["--width", &size.to_string(), "--height", &size.to_string()])
                .args(["--scale", &scale.to_string()])
                .stdout(std::process::Stdio::null())
                .status()
                .expect("run ictool");
            assert!(
                status.success(),
                "ictool could not render {}",
                png.display()
            );
        }
    }
    let status = Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(icns)
        .arg(&iconset)
        .status()
        .expect("run iconutil");
    assert!(
        status.success(),
        "iconutil could not make {}",
        icns.display()
    );
}
