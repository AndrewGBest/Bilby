fn main() {
    // Element debug info lets the UI tests find elements on screen. It is only needed
    // by tests, so release builds leave it out.
    println!("cargo:rerun-if-changed=i18n/po");
    let debug = std::env::var("PROFILE").map(|p| p != "release").unwrap_or(true);
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug).with_bundled_translations("i18n/po");
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint UI failed to compile");

    // The notices owed to everything Crumpet Store is built from (scripts/notices.py), put
    // into the program by a release so that they go wherever it goes: an .exe, an
    // AppImage or an APK has nothing beside it. Other builds say where to find them.
    println!("cargo:rerun-if-env-changed=CRUMPET_NOTICES");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("notices.md");
    match std::env::var("CRUMPET_NOTICES") {
        Ok(path) => {
            println!("cargo:rerun-if-changed={path}");
            std::fs::copy(&path, &out).unwrap_or_else(|e| panic!("the notices at {path}: {e}"));
        }
        Err(_) => std::fs::write(
            &out,
            "# Third-party notices\n\nThis copy of Crumpet Store was not built as a release, so the notices owed to \
             the code it is built from were not put into it. Each release carries them, and \
             `python3 scripts/notices.py` in Crumpet Store's source puts them together.\n",
        )
        .unwrap(),
    }
}
