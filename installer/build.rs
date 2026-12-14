fn main() {
    let payload = std::path::Path::new("payload/setup.exe");
    if !payload.exists() {
        panic!("installer/payload/setup.exe is missing. Run `npm run installer` from the project root, which builds the app first.");
    }
    println!("cargo:rerun-if-changed=payload/setup.exe");
    tauri_build::build()
}
