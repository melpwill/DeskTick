fn main() {
    // Tauriの既定のマニフェストに、高DPIへの対応を足したもの
    let windows = tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest"));
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)) {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
