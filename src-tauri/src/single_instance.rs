//! 单实例防双开守卫：通过本机回环控制套接字确保同时只运行一个 TorFlow 主实例。
//! 若用户双击桌面图标时已有实例常驻托盘，则向主实例发送唤醒信号并优雅退出，
//! 彻底避免重复启动导致的 9150 端口占用（os error 10048）。

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    time::Duration,
};

use tauri::AppHandle;

const WAKE_MAGIC: &[u8] = b"TORFLOW_WAKE_V1\n";
pub const DEFAULT_LOCK_PORT: u16 = 49150;

pub struct SingleInstanceGuard {
    listener: TcpListener,
}

impl SingleInstanceGuard {
    /// 尝试获取主实例锁；若已有实例运行则发送唤醒指令并返回 `None`。
    pub fn acquire_or_wake(port: u16) -> Option<Self> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        match TcpListener::bind(addr) {
            Ok(listener) => Some(Self { listener }),
            Err(_) => {
                if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
                    let _ = stream.write_all(WAKE_MAGIC);
                    let _ = stream.flush();
                }
                None
            }
        }
    }

    /// 在后台监听重复启动的唤醒请求，收到后将隐藏在托盘的主窗口唤回前台。
    pub fn spawn_wake_listener(self, app: AppHandle) {
        std::thread::Builder::new()
            .name("torflow-single-instance".into())
            .spawn(move || {
                for incoming in self.listener.incoming() {
                    let Ok(mut stream) = incoming else {
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 32];
                    if let Ok(n) = stream.read(&mut buf) {
                        if buf[..n].starts_with(b"TORFLOW_WAKE_V1") {
                            crate::tray::show_main_window(&app);
                        }
                    }
                }
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_wakes_existing_owner_without_conflict() {
        let probe = TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port");
        let port = probe.local_addr().expect("addr").port();
        drop(probe);

        let guard = SingleInstanceGuard::acquire_or_wake(port).expect("首次获取主实例锁应成功");
        let listener = guard.listener;
        listener
            .set_nonblocking(false)
            .expect("blocking mode");

        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().expect("应收到重复实例的唤醒连接");
            let mut buf = [0u8; 32];
            let n = s.read(&mut buf).expect("读取唤醒魔数");
            String::from_utf8_lossy(&buf[..n]).to_string()
        });

        let second = SingleInstanceGuard::acquire_or_wake(port);
        assert!(second.is_none(), "重复启动不应再次抢占实例锁");

        let msg = handle.join().expect("listener join");
        assert!(msg.starts_with("TORFLOW_WAKE_V1"));
    }
}
