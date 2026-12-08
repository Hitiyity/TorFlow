fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=icons/128x128.png");
    tauri_build::build();

    // 在 Windows GNU 工具链下，tauri-build 仅通过 cargo:rustc-link-arg-bins 把含 Common-Controls v6
    // 清单的 libresource.a 链接给 bin 目标；cargo test --lib 缺少该清单时会加载 ComCtl32 v5，
    // 进而在导入 TaskDialogIndirect 时报 0xc0000139 (STATUS_ENTRYPOINT_NOT_FOUND)。
    // 在 debug/test profile 下补充链接 libresource.a，release 打包不受影响。
    #[cfg(target_os = "windows")]
    {
        let is_debug = std::env::var("PROFILE").as_deref() == Ok("debug");
        if is_debug {
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                let res = std::path::Path::new(&out_dir).join("libresource.a");
                if res.is_file() {
                    println!("cargo:rustc-link-arg={}", res.display());
                }
            }
        }
    }
}
