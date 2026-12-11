//! script/build-ladybird builds the bridge as part of the Ladybird build.
//!
//! After Ladybird is configured, this script also runs Ninja to rebuild the bridge. So a change in bridge/ needs only a
//! `cargo build`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-env-changed=ZANYBIRD_LADYBIRD_BUILD_DIR");
    println!("cargo:rerun-if-env-changed=ZANYBIRD_SKIP_BRIDGE_BUILD");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("the crate is in the Zanybird checkout");
    let bridge_dir = root.join("bridge");
    rerun_if_changed_recursively(&bridge_dir);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        panic!("Zanybird only runs on macOS so far");
    }

    let build_dir = env::var_os("ZANYBIRD_LADYBIRD_BUILD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("third_party/ladybird/Build/release"));
    let library_dir = build_dir.join("lib");
    let app_dir = build_dir.join("bin/Ladybird.app/Contents/MacOS");

    if build_dir.join("build.ninja").exists() && env::var_os("ZANYBIRD_SKIP_BRIDGE_BUILD").is_none()
    {
        build_bridge(&build_dir);
    }

    if !library_dir.join("libzanybird_bridge.dylib").exists() {
        println!(
            "cargo:warning=The Ladybird bridge is not built yet, so Zanybird will not link. Run script/build-ladybird first."
        );
    }

    println!("cargo:rustc-link-search=native={}", library_dir.display());
    println!("cargo:rustc-link-lib=dylib=zanybird_bridge");
    println!(
        "cargo:rustc-env=ZANYBIRD_LADYBIRD_APP_DIR={}",
        app_dir.display()
    );
    // Cargo does not give the link arguments of a library crate to the executables that use it. So the dependents add
    // this directory to the rpath of their executables.
    println!("cargo:lib_dir={}", library_dir.display());
}

fn build_bridge(build_dir: &Path) {
    let mut command = Command::new("ninja");
    command.arg("-C").arg(build_dir).arg("zanybird_bridge");

    // Ladybird builds its own Rust crates with its own toolchain. Cargo gives this build script variables about the
    // Zanybird toolchain and target. Remove them, so that they do not change the Rust builds of Ladybird.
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
