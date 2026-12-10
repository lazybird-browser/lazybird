//! Links to the bridge, which script/build-ladybird builds as part of Ladybird's own build.
//!
//! Once Ladybird is configured, this also has Ninja bring the bridge up to date, so that editing bridge/ only takes a
//! `cargo build`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-env-changed=ZADYBIRD_LADYBIRD_BUILD_DIR");
    println!("cargo:rerun-if-env-changed=ZADYBIRD_SKIP_BRIDGE_BUILD");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("the crate is in the Zadybird checkout");
    let bridge_dir = root.join("bridge");
    rerun_if_changed_recursively(&bridge_dir);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        panic!("Zadybird only runs on macOS so far");
    }

    let build_dir = env::var_os("ZADYBIRD_LADYBIRD_BUILD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("third_party/ladybird/Build/release"));
    let library_dir = build_dir.join("lib");
    let app_dir = build_dir.join("bin/Ladybird.app/Contents/MacOS");

    if build_dir.join("build.ninja").exists() && env::var_os("ZADYBIRD_SKIP_BRIDGE_BUILD").is_none()
    {
        build_bridge(&build_dir);
    }

    if !library_dir.join("libzadybird_bridge.dylib").exists() {
        println!(
            "cargo:warning=The Ladybird bridge is not built yet, so Zadybird will not link. Run script/build-ladybird first."
        );
    }

    println!("cargo:rustc-link-search=native={}", library_dir.display());
    println!("cargo:rustc-link-lib=dylib=zadybird_bridge");
    println!(
        "cargo:rustc-env=ZADYBIRD_LADYBIRD_APP_DIR={}",
        app_dir.display()
    );
    // Dependents add this to the rpath of their executables, as a library crate's link arguments do not reach them.
    println!("cargo:lib_dir={}", library_dir.display());
}

fn build_bridge(build_dir: &Path) {
    let mut command = Command::new("ninja");
    command.arg("-C").arg(build_dir).arg("zadybird_bridge");

    // Ladybird builds Rust crates of its own with its own toolchain. What Cargo tells this build script about our
    // toolchain and target would leak into those builds, so it is left out.
    for (name, _) in env::vars_os() {
        let Some(name) = name.to_str() else { continue };
        let is_cargo_variable = name.starts_with("CARGO")
            || name.starts_with("RUSTC")
            || name.starts_with("RUSTDOC")
            || name.starts_with("DEP_")
            || matches!(
                name,
                "RUSTUP_TOOLCHAIN"
                    | "RUSTFLAGS"
                    | "TARGET"
                    | "HOST"
                    | "OUT_DIR"
                    | "OPT_LEVEL"
                    | "PROFILE"
                    | "DEBUG"
                    | "NUM_JOBS"
            );
        if is_cargo_variable {
            command.env_remove(name);
        }
    }

    let status = command
        .status()
        .expect("Ninja runs; install it with `brew install ninja`");
    if !status.success() {
        panic!("Building the Ladybird bridge failed; see the output above");
    }
}

fn rerun_if_changed_recursively(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        rerun_if_changed_recursively(&entry.path());
    }
}
