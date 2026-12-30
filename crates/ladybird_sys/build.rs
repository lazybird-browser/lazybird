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
    println!("cargo:rerun-if-env-changed=LAZYBIRD_LADYBIRD_BUILD_DIR");
    println!("cargo:rerun-if-env-changed=LAZYBIRD_SKIP_BRIDGE_BUILD");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("the crate is in the Lazybird checkout");
    let root = without_verbatim_prefix(root);
    let bridge_dir = root.join("bridge");
    rerun_if_changed_recursively(&bridge_dir);

    let build_dir = env::var_os("LAZYBIRD_LADYBIRD_BUILD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("third_party/ladybird/Build/release"));
    // CMake installs libraries in lib64 on some Linux distributions, such as Fedora.
    let library_dir = ["lib", "lib64"]
        .into_iter()
        .map(|name| build_dir.join(name))
        .find(|dir| {
            ["liblagom-ak.so", "liblagom-ak.dylib", "lagom-ak.lib"]
                .into_iter()
                .any(|name| dir.join(name).exists())
        })
        .unwrap_or_else(|| build_dir.join("lib"));
    // Ladybird finds its helper processes and resources from the directory of its executable.
    let (app_dir, bridge_library) = match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => (
            build_dir.join("bin/Ladybird.app/Contents/MacOS"),
            "liblazybird_bridge.dylib",
        ),
        Ok("linux") => (build_dir.join("bin"), "liblazybird_bridge.so"),
        // The import library, which the linker reads. The DLL is in `bin`.
        Ok("windows") => (build_dir.join("bin"), "lazybird_bridge.lib"),
        _ => panic!("Lazybird runs only on macOS, Linux and Windows"),
    };

    if build_dir.join("build.ninja").exists() && env::var_os("LAZYBIRD_SKIP_BRIDGE_BUILD").is_none()
    {
        // script/build-ladybird holds this lock while it builds. A second Ninja run in the same directory would race
        // it, so leave the bridge to that build.
        let lock = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(build_dir.join(".lazybird-build.lock"))
            .expect("the Ladybird build directory is writable");
        match lock.try_lock() {
            Ok(()) => build_bridge(&build_dir),
            Err(fs::TryLockError::WouldBlock) => println!(
                "cargo:warning=A build of Ladybird is running, so the bridge is left as it is until that build ends."
            ),
            Err(fs::TryLockError::Error(error)) => {
                panic!("Locking the Ladybird build failed: {error}")
            }
        }
    }

    if !library_dir.join(bridge_library).exists() {
        println!(
            "cargo:warning=The Ladybird bridge is not built yet, so Lazybird will not link. Run script/build-ladybird first."
        );
    }

    println!("cargo:rustc-link-search=native={}", library_dir.display());
    println!("cargo:rustc-link-lib=dylib=lazybird_bridge");
    println!(
        "cargo:rustc-env=LAZYBIRD_LADYBIRD_APP_DIR={}",
        app_dir.display()
    );
    // Cargo does not give the link arguments of a library crate to the executables that use it. So the dependents add
    // this directory to the rpath of their executables.
    println!("cargo:lib_dir={}", library_dir.display());
}

/// `canonicalize` gives `\\?\C:\…` on Windows, which CMake and Ninja don't always accept.
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|path| path.strip_prefix(r"\\?\")) {
        Some(path) => PathBuf::from(path),
        None => path,
    }
}

fn build_bridge(build_dir: &Path) {
    let mut command = Command::new("ninja");
    command.arg("-C").arg(build_dir).arg("lazybird_bridge");

    // Ladybird builds its own Rust crates with its own toolchain. Cargo gives this build script variables about the
    // Lazybird toolchain and target. Remove them, so that they do not change the Rust builds of Ladybird.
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
        .expect("Ninja runs; mise installs it with `mise install`");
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
