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
    Failed(String, String),
}

/// 通道断开是否算任务中断：检测/下载线程发完终局事件
/// （Available/ReadyToRestart/UpToDate/Failed）就退出、发送端随之
/// 断开，这是正常结束；只有没收到任何终局事件就断开（线程异常
/// 退出）才是中断。Available 还会在同一帧把 update_rx 换成下载
/// 线程的新通道，若不区分，正常断开会误杀刚启动的下载并报
/// 「更新任务中断」。
pub(crate) fn update_disconnected_is_failure(
    disconnected: bool, terminal_seen: bool) -> bool {
    disconnected && !terminal_seen
}

#[derive(Clone)]
pub(crate) enum UpdateStatus {
    Checking,
    UpToDate,
    Found(String),
    Downloading(u8),
    Restarting,
    Failed(String, String),
}

/// 检测接口 HTTP 状态对应的失败文案：限流/无发布/服务器错误
/// 分开报，不再一律「无法连接」误导排查
pub(crate) fn update_check_status_failure(
    code: u16) -> (&'static str, &'static str) {
    match code {
        403 | 429 => ("检测失败：更新服务器限流，稍后再试",
                      "Check failed: update server rate limited, try again later"),
        404 => ("检测失败：暂无发布版本",
                "Check failed: no release published yet"),
        _ => ("检测失败：更新服务器返回错误",
              "Check failed: update server returned an error"),
    }
}

/// 从 Release 资产里挑可下载程序：优先 robot-blocks.exe，
/// 其次任意 .exe；链接为空视为没有可下载程序，不进下载流程
pub(crate) fn pick_update_asset(
    v: &serde_json::Value) -> Option<(String, u64)> {
    let arr = v.get("assets")?.as_array()?;
    let asset = arr.iter().find(|a|
        a.get("name").and_then(|n| n.as_str())
            == Some("robot-blocks.exe"))
        .or_else(|| arr.iter().find(|a|
            a.get("name").and_then(|n| n.as_str())
                .map(|n| n.ends_with(".exe")).unwrap_or(false)))?;
    let url = asset.get("browser_download_url")
        .and_then(|u| u.as_str()).unwrap_or("");
    if url.is_empty() { return None; }
    Some((url.to_string(),
          asset.get("size").and_then(|n| n.as_u64()).unwrap_or(0)))
}

/// 单次检测；第二项为是否值得重试（仅网络层失败：
/// 连不上/读响应中断。限流、无发布、数据异常重试也没用）
fn check_latest_version_once() -> (UpdateEvent, bool) {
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
                let ev = match tag {
                    Some(tag) if version_newer(&tag, VERSION) => {
                        match v.as_ref().and_then(pick_update_asset) {
                            Some((url, size)) => UpdateEvent::Available {
                                tag, url, size,
                            },
                            None => UpdateEvent::Failed("检测失败：新版本没有可下载的程序".into(), "Check failed: no downloadable program in the new release".into()),
                        }
                    }
                    Some(_) => UpdateEvent::UpToDate,
                    None => UpdateEvent::Failed("检测失败：无法读取版本信息".into(), "Check failed: could not read version information".into()),
                };
                (ev, false)
            }
            Err(_) => (UpdateEvent::Failed("检测失败：无法读取版本信息".into(), "Check failed: could not read version information".into()), true),
        },
        Err(ureq::Error::Status(code, _)) => {
            let (zh, en) = update_check_status_failure(code);
            (UpdateEvent::Failed(zh.into(), en.into()), false)
        }
        Err(e) => (UpdateEvent::Failed(
            format!("检测失败：无法连接更新服务器（{e}）"),
            format!("Check failed: could not connect to the update server ({e})")), true),
    }
}

pub(crate) fn check_latest_version() -> UpdateEvent {
    // 网络抖动自动重试两次（后台线程，不卡界面），
    // 仍失败才报最后一次的真实原因
    let mut attempt = 0;
    loop {
        let (ev, retryable) = check_latest_version_once();
        if !retryable || attempt >= 2 { return ev; }
        attempt += 1;
        std::thread::sleep(std::time::Duration::from_secs(attempt));
    }
}

/// 更新包按旧方式下载到 exe 旁的 .exe.new 缓存文件，
/// 与 exe 同目录同盘，安装时直接改名替换；更新完成后清掉缓存。
pub(crate) fn update_tmp_path() -> std::path::PathBuf {
    std::env::current_exe()
        .map(|exe| exe.with_extension("exe.new"))
        .unwrap_or_else(|_| std::path::PathBuf::from("robot-blocks.exe.new"))
}

/// 单次下载；失败返回 (中文, 英文, 是否值得重试)。
/// 只有网络层失败（连不上/中途断/文件截断）重试，
/// 本地写文件失败、文件无效重试也没用，直接报
fn download_update_once(url: &str, size: u64,
                   tx: &std::sync::mpsc::Sender<UpdateEvent>)
    -> Result<std::path::PathBuf, (&'static str, &'static str, bool)> {
    use std::io::{Read, Write};
    let tmp = update_tmp_path();
    let resp = match ureq::get(url)
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(600))
        .call() {
        Ok(r) => r,
        Err(ureq::Error::Status(_, _)) => return Err((
            "下载更新失败：更新服务器返回错误",
            "Download failed: update server returned an error", false)),
        Err(_) => return Err((
            "下载更新失败：无法连接更新服务器",
            "Download failed: could not connect to the update server", true)),
    };
    let mut reader = resp.into_reader();
    let mut file = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(_) => return Err((
            "下载更新失败：无法创建更新缓存文件",
            "Download failed: could not create the update cache file", false)),
    };
    let mut buf = [0u8; 65536];
    let mut done = 0u64;
    let mut last_pct = 0u8;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    drop(file);
                    let _ = std::fs::remove_file(&tmp);
                    return Err((
                        "下载更新失败：无法写入更新缓存文件",
                        "Download failed: could not write the update cache file",
                        false));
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
                drop(file);
                let _ = std::fs::remove_file(&tmp);
                return Err((
                    "下载更新失败：连接中断",
                    "Download failed: connection interrupted", true));
            }
        }
    }
    if file.flush().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err((
            "下载更新失败：无法写入更新缓存文件",
            "Download failed: could not write the update cache file", false));
    }
    drop(file);
    if size > 0 && done != size {
        let _ = std::fs::remove_file(&tmp);
        return Err((
            "下载更新失败：文件不完整",
            "Download failed: incomplete file", true));
    }
    let head_ok = std::fs::read(&tmp)
        .map(|b| b.len() > 1_000_000 && &b[..2] == b"MZ")
        .unwrap_or(false);
    if !head_ok {
        let _ = std::fs::remove_file(&tmp);
        return Err((
            "下载更新失败：文件无效",
            "Download failed: invalid file", false));
    }
    Ok(tmp)
}

pub(crate) fn download_update(url: &str, size: u64,
                   tx: &std::sync::mpsc::Sender<UpdateEvent>) {
    // 网络中断自动重试两次（从头下，进度回零重报），
    // 仍失败才报最后一次的真实原因
    let mut attempt = 0;
    loop {
        match download_update_once(url, size, tx) {
            Ok(tmp) => {
                let _ = tx.send(UpdateEvent::ReadyToRestart(tmp));
                return;
            }
            Err((zh, en, retryable)) => {
                if !retryable || attempt >= 2 {
                    let _ = tx.send(UpdateEvent::Failed(zh.into(), en.into()));
                    return;
                }
                attempt += 1;
                let _ = tx.send(UpdateEvent::Progress(0));
                std::thread::sleep(
                    std::time::Duration::from_secs(attempt));
            }
        }
    }
}

pub(crate) fn install_update(tmp: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    if std::fs::rename(&exe, &old).is_err() {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    // 缓存与 exe 同目录，直接改名替换；完成后清掉缓存文件，
    // 旧版 .old 尽量当场删（被占用时新版启动再清）
    let moved = std::fs::rename(tmp, &exe).is_ok();
    let _ = std::fs::remove_file(tmp);
    if moved {
        let _ = std::fs::remove_file(&old);
    }
    if !moved {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return None;
    }
    Some(exe)
}

pub(crate) fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        // 更新完成后清缓存：删 exe 旁的 .old 与 .new 残留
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
            // 线程 panic 也要发终局事件带真实原因，
            // 不能只断通道让界面报「更新任务中断」
            let ev = std::panic::catch_unwind(check_latest_version)
                .unwrap_or_else(|e| {
                    let msg = e.downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| e.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "未知错误".into());
                    UpdateEvent::Failed(
                        format!("检测失败：{msg}"),
                        format!("Check failed: {msg}"))
                });
            let _ = tx.send(ev);
        });
    }
    pub(crate) fn start_update_download(&mut self, url: String, size: u64) {
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            if std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(
                    || download_update(&url, size, &tx2))).is_err() {
                let _ = tx.send(UpdateEvent::Failed(
                    "下载更新失败：下载线程异常退出".into(),
                    "Download failed: download thread exited abnormally".into()));
            }
        });
    }
}
