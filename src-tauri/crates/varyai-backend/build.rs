fn main() {
    // Windows: Embed Common Controls v6 manifest for unit-test binaries.
    // `tauri` / `tauri-plugin-dialog` import TaskDialogIndirect from comctl32 v6;
    // without this manifest, test binaries fail at startup with
    // STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139).
    #[cfg(target_os = "windows")]
    {
        let manifest_path = std::path::PathBuf::from(
            std::env::var("CARGO_MANIFEST_DIR").expect("missing CARGO_MANIFEST_DIR"),
        )
        .join("..")
        .join("..")
        .join("common-controls.manifest");
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
        println!("cargo:rerun-if-changed={}", manifest_path.display());
    }
}
