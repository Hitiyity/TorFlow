//! Windows 系统代理的一键设置与恢复。
//!
//! 诚实说明：系统代理是「便利」功能，不等于强匿名。它把系统 WinINET 代理指到 TorFlow 的
//! SOCKS5 端口，让支持系统代理的应用（新版 Chrome/Edge、部分程序）自动走 Tor。局限：
//! 1) 部分应用不读系统代理，仍会直连；2) DNS 可能在本机解析（泄漏）；3) 无法强制所有流量。
//! 因此本功能定位为「开箱即用」的便利开关，安全边界以 SecurityPage 的说明为准。

#[cfg(windows)]
mod imp {
    use winreg::enums::*;
    use winreg::RegKey;

    const KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    // WinINET 通知常量（InternetSetOption）。
    const INTERNET_OPTION_SETTINGS_CHANGED: u32 = 39;
    const INTERNET_OPTION_REFRESH: u32 = 37;

    // 手动 FFI 声明，避免额外引入 windows-sys 特性；MinGW 自带 wininet 导入库。
    #[link(name = "wininet")]
    extern "system" {
        fn InternetSetOptionW(
            h_internet: *mut std::os::raw::c_void,
            dw_option: u32,
            lp_buffer: *mut std::os::raw::c_void,
            dw_buffer_length: u32,
        ) -> i32;
    }

    fn refresh() {
        unsafe {
            let _ = InternetSetOptionW(
                std::ptr::null_mut(),
                INTERNET_OPTION_SETTINGS_CHANGED,
                std::ptr::null_mut(),
                0,
            );
            let _ = InternetSetOptionW(
                std::ptr::null_mut(),
                INTERNET_OPTION_REFRESH,
                std::ptr::null_mut(),
                0,
            );
        }
    }

    fn read_current() -> Result<(u32, String), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu
            .open_subkey(KEY_PATH)
            .map_err(|e| format!("Failed to open Windows registry: {e}"))?;
        let enable: u32 = key.get_value("ProxyEnable").unwrap_or(0);
        let server: String = key.get_value("ProxyServer").unwrap_or_default();
        Ok((enable, server))
    }

    fn write(enable: u32, server: &str) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(KEY_PATH)
            .map_err(|e| format!("Failed to write Windows registry: {e}"))?;
        key.set_value("ProxyEnable", &enable)
            .map_err(|e| format!("Failed to set ProxyEnable: {e}"))?;
        key.set_value("ProxyServer", &server.to_string())
            .map_err(|e| format!("Failed to set ProxyServer: {e}"))?;
        refresh();
        Ok(())
    }

    /// 开启系统代理：先返回原始 (ProxyEnable, ProxyServer) 供后续恢复，再写入 SOCKS5 地址。
    pub fn enable(port: u16) -> Result<(u32, String), String> {
        let prev = read_current()?;
        write(1, &format!("socks=127.0.0.1:{port}"))?;
        Ok(prev)
    }

    /// 关闭系统代理：优先恢复原始值，否则置 ProxyEnable=0（保留 ProxyServer）。
    pub fn disable(prev: Option<(u32, String)>) -> Result<(), String> {
        match prev {
            Some((enable, server)) => write(enable, &server),
            None => write(0, ""),
        }
    }

    /// 判断系统代理当前是否指向 TorFlow 的 SOCKS5 端口。
    pub fn is_torflow_active(port: u16) -> bool {
        read_current()
            .map(|(e, s)| e == 1 && s.contains(&format!("127.0.0.1:{port}")))
            .unwrap_or(false)
    }
}

/// 非 Windows 平台的占位实现（TorFlow 面向 Windows，但仍需能编译）。
#[cfg(not(windows))]
mod imp {
    pub fn enable(_port: u16) -> Result<(u32, String), String> {
        Err("System proxy toggle is only supported on Windows".into())
    }
    pub fn disable(_prev: Option<(u32, String)>) -> Result<(), String> {
        Err("System proxy toggle is only supported on Windows".into())
    }
    pub fn is_torflow_active(_port: u16) -> bool {
        false
    }
}

pub use imp::{disable, enable, is_torflow_active};
