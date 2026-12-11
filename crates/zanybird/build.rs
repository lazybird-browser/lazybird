fn main() {
    // The executable loads the bridge and Ladybird's libraries from the Ladybird build. So the rpath must point there.
    println!("cargo:rerun-if-env-changed=DEP_ZANYBIRD_BRIDGE_LIB_DIR");
    if let Ok(library_dir) = std::env::var("DEP_ZANYBIRD_BRIDGE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{library_dir}");
    }

    // The executable runs outside an app bundle. So it carries the Info.plist that gives macOS the application name.
    let info_plist =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("Info.plist");
    println!("cargo:rerun-if-changed={}", info_plist.display());
    println!(
        "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        info_plist.display()
    );
}
