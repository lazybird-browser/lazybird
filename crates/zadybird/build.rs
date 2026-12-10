fn main() {
    // The bridge and Ladybird's libraries are loaded from the Ladybird build, which the executable has to find them in.
    println!("cargo:rerun-if-env-changed=DEP_ZADYBIRD_BRIDGE_LIB_DIR");
    if let Ok(library_dir) = std::env::var("DEP_ZADYBIRD_BRIDGE_LIB_DIR") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{library_dir}");
    }
}
