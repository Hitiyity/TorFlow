//! 内置浏览器：启动浏览器实例，经 TorFlow 的 SOCKS5 代理走 Tor。
//!
//! 优先 Mullvad Browser（Tor 团队出品的抗指纹浏览器：禁用 WebRTC、统一指纹、letterboxing、
//! 内建 NoScript/uBlock，并写 user.js 指向 TorFlow 的 SOCKS5）。找不到时回退 Chrome
//! （`--incognito` + 独立 `--user-data-dir`）或 Edge（`--inprivate`）。
//!
//! 诚实说明：Mullvad Browser 提供接近 Tor Browser 的抗指纹防护，但流量仍需 TorFlow 的 Tor
//! 已连接（它被硬指向 127.0.0.1 的 SOCKS5，TorFlow 没开就连不上，等于 kill switch）。
//! 回退到 Chrome/Edge 时匿名性明显更弱（有浏览器指纹、WebRTC 可能泄漏）。

use std::path::{Path, PathBuf};

/// 定位 Chrome 可执行文件。
fn find_chrome() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
    ];
    if let Ok(exe_dir) = std::env::current_exe().and_then(|p| {
        p.parent()
            .map(|d| d.to_path_buf())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no parent"))
    }) {
        candidates.push(exe_dir.join(r"MullvadBrowser\mullvadbrowser.exe"));
        candidates.push(exe_dir.join(r"Mullvad Browser\Browser\mullvadbrowser.exe"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join(r"Google\Chrome\Application\chrome.exe"));
    }
    for c in &candidates {
        if c.is_file() {
            return Some(c.clone());
        }
    }
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(root)
                .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe")
            {
                if let Ok(v) = key.get_value::<String, _>("") {
                    let p = PathBuf::from(v);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

/// 定位 Edge 可执行文件。
fn find_edge() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    for c in candidates {
        let p = Path::new(c);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(root)
                .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe")
            {
                if let Ok(v) = key.get_value::<String, _>("") {
                    let p = PathBuf::from(v);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

/// 定位 Mullvad Browser 可执行文件（新版主程序为 mullvadbrowser.exe，旧版为 firefox.exe）。
fn find_mullvad_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe_dir) = std::env::current_exe().and_then(|p| {
        p.parent()
            .map(|d| d.to_path_buf())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no parent"))
    }) {
        candidates.push(exe_dir.join(r"MullvadBrowser\mullvadbrowser.exe"));
        candidates.push(exe_dir.join(r"Mullvad Browser\Browser\mullvadbrowser.exe"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join(r"Mullvad\MullvadBrowser\Release\mullvadbrowser.exe"));
        candidates.push(PathBuf::from(&local).join(r"Mullvad Browser\Browser\mullvadbrowser.exe"));
        candidates.push(PathBuf::from(&local).join(r"Mullvad Browser\Browser\firefox.exe"));
    }
    if let Ok(pf) = std::env::var("PROGRAMFILES") {
        candidates.push(PathBuf::from(&pf).join(r"Mullvad Browser\Browser\mullvadbrowser.exe"));
        candidates.push(PathBuf::from(&pf).join(r"Mullvad Browser\Browser\firefox.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// 定位 Mullvad Browser 的默认 profile 目录（用于写 user.js 覆盖代理设置）。
fn find_mullvad_profile() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    let bases = [
        PathBuf::from(&appdata).join("Mullvad").join("MullvadBrowser").join("Profiles"),
        PathBuf::from(&appdata).join("Mullvad Browser").join("Profiles"),
    ];
    let mut found: Vec<PathBuf> = Vec::new();
    for base in bases {
        if let Ok(entries) = std::fs::read_dir(&base) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && p.join("prefs.js").is_file() {
                    found.push(p);
                }
            }
        }
    }
    // 优先 default-release，否则取第一个。
    found
        .iter()
        .find(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().contains("default-release"))
                .unwrap_or(false)
        })
        .cloned()
        .or_else(|| found.into_iter().next())
}

/// 写 user.js，让 Mullvad Browser 把全部流量经 TorFlow 的 SOCKS5 代理（含远程 DNS）。
fn write_mullvad_proxy_userjs(profile: &Path, proxy_port: u16) -> Result<(), String> {
    let content = format!(
        "// Generated by TorFlow: route Mullvad Browser through TorFlow SOCKS5 (127.0.0.1:{proxy_port})\n\
         user_pref(\"network.proxy.type\", 1);\n\
         user_pref(\"network.proxy.socks\", \"127.0.0.1\");\n\
         user_pref(\"network.proxy.socks_port\", {proxy_port});\n\
         user_pref(\"network.proxy.socks_version\", 5);\n\
         user_pref(\"network.proxy.socks_remote_dns\", true);\n"
    );
    std::fs::write(profile.join("user.js"), content)
        .map_err(|e| format!("Failed to write Mullvad Browser proxy config: {e}"))
}

/// 定位打包进 TorFlow 资源的 Mullvad Browser 安装器（用于首次自动安装）。
fn find_mullvad_installer() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_default();
    let candidates = vec![
        exe_dir.join("resources").join("mullvad-browser-setup.exe"),
        exe_dir.join("mullvad-browser-setup.exe"),
    ];
    #[cfg(debug_assertions)]
    let candidates = {
        let mut c = candidates;
        c.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("mullvad-browser-setup.exe"),
        );
        c
    };
    candidates.into_iter().find(|p| p.is_file())
}

/// 静默安装 Mullvad Browser（安装器随 TorFlow 资源提供，装到用户目录，无需提权）。
fn install_mullvad_browser(installer: &Path) -> Result<(), String> {
    let status = std::process::Command::new(installer)
        .arg("/S")
        .status()
        .map_err(|e| format!("Failed to launch Mullvad Browser installer: {e}"))?;
    if !status.success() {
        return Err(format!("Mullvad Browser installation failed (exit code {:?})", status.code()));
    }
    Ok(())
}

/// 首次安装后跑一次 Mullvad Browser 以生成默认 profile，随后写 user.js 并重启生效。
fn warm_up_mullvad_profile(exe: &Path) {
    if let Ok(mut child) = std::process::Command::new(exe).arg("about:blank").spawn() {
        std::thread::sleep(std::time::Duration::from_secs(6));
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", "mullvadbrowser.exe"])
            .output();
    }
}

/// 启动内置浏览器：优先 Mullvad Browser（抗指纹，走 TorFlow SOCKS5），回退 Chrome/Edge 无痕。
pub fn open_tor_browser(proxy_port: u16, profile_dir: &Path) -> Result<(), String> {
    // 若未安装 Mullvad Browser 但打包了安装器，先静默安装（首次）。
    if find_mullvad_browser().is_none() {
        if let Some(installer) = find_mullvad_installer() {
            install_mullvad_browser(&installer)?;
        }
    }
    // 优先 Mullvad Browser：写 user.js 指向 TorFlow 的 SOCKS5 后启动，提供抗指纹防护。
    if let Some(exe) = find_mullvad_browser() {
        let mut prof = find_mullvad_profile();
        if prof.is_none() {
            // 刚安装时 profile 尚未生成，先跑一次生成，再写 user.js。
            warm_up_mullvad_profile(&exe);
            prof = find_mullvad_profile();
        }
        let Some(p) = prof else {
            return Err(
                "Unable to locate Mullvad Browser profile directory; launch aborted to prevent direct-connection leak. Please retry.".into(),
            );
        };
        write_mullvad_proxy_userjs(&p, proxy_port)?;
        let _child = std::process::Command::new(&exe)
            .arg("https://check.torproject.org")
            .spawn()
            .map_err(|e| format!("Failed to launch Mullvad Browser: {e}"))?;
        return Ok(());
    }

    // 回退：Chrome / Edge 无痕 + 独立 profile + 强制远程 DNS 防泄漏，经 SOCKS5 代理。
    let proxy = format!("socks5://127.0.0.1:{proxy_port}");
    let dns_guard = "MAP * ~NOTFOUND , EXCLUDE 127.0.0.1";
    let profile = profile_dir.to_string_lossy().to_string();

    if let Some(chrome) = find_chrome() {
        let _child = std::process::Command::new(&chrome)
            .arg("--incognito")
            .arg(format!("--proxy-server={proxy}"))
            .arg(format!("--host-resolver-rules={dns_guard}"))
            .arg(format!("--user-data-dir={profile}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("https://check.torproject.org")
            .spawn()
            .map_err(|e| format!("Failed to launch Chrome: {e}"))?;
        return Ok(());
    }

    if let Some(edge) = find_edge() {
        let _child = std::process::Command::new(&edge)
            .arg("--inprivate")
            .arg(format!("--proxy-server={proxy}"))
            .arg(format!("--host-resolver-rules={dns_guard}"))
            .arg(format!("--user-data-dir={profile}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("https://check.torproject.org")
            .spawn()
            .map_err(|e| format!("Failed to launch Edge: {e}"))?;
        return Ok(());
    }

    Err("No Mullvad Browser, Chrome, or Edge installation found. Install Mullvad Browser from https://mullvad.net/browser and click here again to auto-route it through Tor.".into())
}
