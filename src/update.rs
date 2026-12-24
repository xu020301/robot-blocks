//! 自动更新：检查最新版、下载校验、覆盖重启。

use crate::*;

/// 解析版本号 "v0.31" / "0.31.1" 为数字段
pub(crate) fn parse_version(text: &str) -> Vec<u32> {
    text.trim().trim_start_matches('v').split('.')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit())
            .collect::<String>().parse::<u32>().unwrap_or(0))
        .collect()
}

pub(crate) fn version_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parse_version(latest), parse_version(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0),
                      b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}

pub(crate) enum UpdateEvent {
    Available { tag: String, url: String, size: u64 },
    Progress(u8),
    ReadyToRestart(std::path::PathBuf),
    UpToDate,
    Failed(&'static str, &'static str),
}

#[derive(Clone)]
pub(crate) enum UpdateStatus {
    Checking,
    UpToDate,
    Found(String),
    Downloading(u8),
    Restarting,
    Failed(&'static str, &'static str),
}

pub(crate) fn check_latest_version() -> UpdateEvent {
    let url = "https://api.github.com/repos/xu020301/robot-blocks/releases/latest";
    match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .call() {
        Ok(resp) => match resp.into_string() {
            Ok(text) => {
                let v = serde_json::from_str::<serde_json::Value>(&text).ok();
                let tag = v.as_ref()
                    .and_then(|v| v.get("tag_name"))
                    .and_then(|t| t.as_str()).map(|t| t.to_string());
                match tag {
                    Some(tag) if version_newer(&tag, VERSION) => {
                        let asset = v.as_ref()
                            .and_then(|v| v.get("assets"))
                            .and_then(|a| a.as_array())
                            .and_then(|arr| arr.iter().find(|a|
                                a.get("name").and_then(|n| n.as_str())
                                    == Some("robot-blocks.exe"))
                                .or_else(|| arr.iter().find(|a|
                                    a.get("name").and_then(|n| n.as_str())
                                        .map(|n| n.ends_with(".exe"))
                                        .unwrap_or(false))));
                        match asset {
                            Some(a) => UpdateEvent::Available {
                                tag: tag.clone(),
                                url: a.get("browser_download_url")
                                    .and_then(|u| u.as_str())
                                    .unwrap_or("").to_string(),
                                size: a.get("size")
                                    .and_then(|n| n.as_u64()).unwrap_or(0),
                            },
                            None => UpdateEvent::Failed(
                                "检测失败：新版本没有可下载的程序",
                                "Check failed: no downloadable program in the new release"),
                        }
                    }
                    Some(_) => UpdateEvent::UpToDate,
                    None => UpdateEvent::Failed(
                        "检测失败：无法读取版本信息",
                        "Check failed: could not read version information"),
                }
            }
            Err(_) => UpdateEvent::Failed(
                "检测失败：无法读取版本信息",
                "Check failed: could not read version information"),
        },
        Err(_) => UpdateEvent::Failed(
            "检测失败：无法连接更新服务器",
            "Check failed: could not connect to the update server"),
    }
}

/// 更新包下载到系统临时目录，不落在 exe 旁（桌面不留 .new）。
pub(crate) fn update_tmp_path() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!(
        "robot-blocks-update-{}-{}.exe.new",
        std::process::id(), nanos))
}

pub(crate) fn download_update(url: &str, size: u64,
                   tx: &std::sync::mpsc::Sender<UpdateEvent>) {
    use std::io::{Read, Write};
    let tmp = update_tmp_path();
    let resp = match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(600))
        .call() {
        Ok(r) => r,
        Err(_) => { let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法连接更新服务器",
            "Download failed: could not connect to the update server")); return; }
    };
    let mut reader = resp.into_reader();
    let mut file = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(_) => { let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法创建临时文件",
            "Download failed: could not create a temporary file")); return; }
    };
    let mut buf = [0u8; 65536];
    let mut done = 0u64;
    let mut last_pct = 0u8;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                    let _ = tx.send(UpdateEvent::Failed(
                        "下载更新失败：无法写入临时文件",
                        "Download failed: could not write the temporary file"));
                    return;
                }
                done += n as u64;
                if size > 0 {
                    let pct = ((done.saturating_mul(100) / size).min(100)) as u8;
                    if pct != last_pct {
                        last_pct = pct;
                        let _ = tx.send(UpdateEvent::Progress(pct));
                    }
                }
            }
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
                let _ = tx.send(UpdateEvent::Failed(
                    "下载更新失败：连接中断",
                    "Download failed: connection interrupted"));
                return;
            }
        }
    }
    if file.flush().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：无法写入临时文件",
            "Download failed: could not write the temporary file")); return;
    }
    drop(file);
    if size > 0 && done != size {
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：文件不完整",
            "Download failed: incomplete file"));
        return;
    }
    let head_ok = std::fs::read(&tmp)
        .map(|b| b.len() > 1_000_000 && &b[..2] == b"MZ")
        .unwrap_or(false);
    if !head_ok {
        let _ = std::fs::remove_file(&tmp);
        let _ = tx.send(UpdateEvent::Failed(
            "下载更新失败：文件无效",
            "Download failed: invalid file"));
        return;
    }
    let _ = tx.send(UpdateEvent::ReadyToRestart(tmp));
}

pub(crate) fn install_update(tmp: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    if std::fs::rename(&exe, &old).is_err() {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    // 临时目录与 exe 可能不同盘，rename 失败时改复制再删临时文件
    let moved = std::fs::rename(tmp, &exe).is_ok()
        || std::fs::copy(tmp, &exe).is_ok();
    let _ = std::fs::remove_file(tmp);
    if !moved {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return None;
    }
    Some(exe)
}

pub(crate) fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        // 清理旧版留在 exe 旁（桌面）的 .old 与 .new 残留
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
    // 清理临时目录里超过一天的更新残留（不动正在下载的）
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("robot-blocks-update-")
                && name.ends_with(".exe.new") {
                let stale = entry.metadata()
                    .and_then(|m| m.modified()).ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|age| age > std::time::Duration::from_secs(86_400))
                    .unwrap_or(false);
                if stale {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}


/// AI 助手请求（默认关闭，模块面板开启后可用）：用户自选 OpenAI 兼容接口。
/// 内容会发送到用户配置的接口；第三方/免费模型可能用对话训练，
/// 界面里明示勿发隐私，失败/限流如实报错。

impl App {
    pub(crate) fn start_update_check(&mut self, manual: bool) {
        if self.update_rx.is_some() { return; }
        self.update_manual = manual;
        self.update_status = if manual {
            Some(UpdateStatus::Checking)
        } else { None };
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check_latest_version());
        });
    }
    pub(crate) fn start_update_download(&mut self, url: String, size: u64) {
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || download_update(&url, size, &tx));
    }
}
