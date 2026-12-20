fn main() {
    // The Mac's Dock icon is copied into the app as it is compiled: without
    // this a new `icon.icns` (scripts/macos-icon.sh) isn't taken until
    // something else changes.
    println!("cargo:rerun-if-changed=icons/icon.icns");
    tauri_build::build()
}
