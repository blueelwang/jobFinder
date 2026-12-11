//! 基于 Tauri 2 WebView 的合规 `BrowserPort` 实现（ARCHITECTURE 第 7.2、11 节）。
//!
//! 关键安全与合规边界：
//! - 外部招聘平台窗口不授予任何 Tauri IPC 权限（capabilities 仅绑定 `"main"` 窗口）。
//! - 通过 `WebviewWindowBuilder::on_document_title_changed` + ACK 驱动的分片协议回传页面只读抽取结果：
//!   既规避 macOS WKWebView 对 `document.title` ~1024 字符的截断限制，又保证零丢包、零 `unsafe`、
//!   不受目标站点 CSP 限制、不向外部页面暴露任何 IPC。
//! - 仅在用户本人登录的会话中打开正常网页并读取页面已渲染内容。
//! - 检测到验证码 / 风控（`challenge: true`）时自动将窗口前置，交由用户本人处理，不做任何绕过。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use jf_core::ports::{BrowserPort, SourceError};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;

const LOGIN_WINDOW_LABEL: &str = "source-login";
const BROWSE_WINDOW_LABEL: &str = "source-browse";
const EXTRACT_WINDOW_LABEL: &str = "source-extract";
const TITLE_PREFIX: &str = "__JF_EXTRACT__:";
/// 每片字符数（远小于 macOS WKWebView 对 document.title 约 1024 字符的上限）。
const CHUNK_CHARS: usize = 360;

struct ChunkTransfer {
    req_id: u64,
    expected_idx: usize,
    total: Option<usize>,
    buffer: String,
    sender: oneshot::Sender<String>,
}

enum ChunkStep {
    Ignored,
    NeedNext { req_id: u64, next_idx: usize },
    Done { req_id: u64 },
}

fn parse_chunk_title(title: &str) -> Option<(u64, usize, usize, &str)> {
    let rest = title.strip_prefix(TITLE_PREFIX)?;
    let (id_str, after_id) = rest.split_once(':')?;
    let (progress, payload) = after_id.split_once(':')?;
    let (idx_str, total_str) = progress.split_once('/')?;
    let req_id = id_str.parse::<u64>().ok()?;
    let idx = idx_str.parse::<usize>().ok()?;
    let total = total_str.parse::<usize>().ok()?;
    if total == 0 || idx >= total {
        return None;
    }
    Some((req_id, idx, total, payload))
}

fn handle_chunk_title(slot: &mut Option<ChunkTransfer>, title: &str) -> ChunkStep {
    let Some((req_id, idx, total, payload)) = parse_chunk_title(title) else {
        return ChunkStep::Ignored;
    };

    let matches = slot
        .as_ref()
        .is_some_and(|t| t.req_id == req_id && t.expected_idx == idx);
    if !matches {
        return ChunkStep::Ignored;
    }

    let is_last = {
        let transfer = slot.as_mut().expect("checked above");
        if let Some(prev_total) = transfer.total
            && prev_total != total
        {
            return ChunkStep::Ignored;
        }
        transfer.total = Some(total);
        transfer.buffer.push_str(payload);
        transfer.expected_idx += 1;
        transfer.expected_idx >= total
    };

    if is_last {
        if let Some(done) = slot.take() {
            let _ = done.sender.send(done.buffer);
        }
        ChunkStep::Done { req_id }
    } else {
        ChunkStep::NeedNext {
            req_id,
            next_idx: idx + 1,
        }
    }
}

type PendingResult = Arc<Mutex<Option<ChunkTransfer>>>;
type PendingLoad = Arc<Mutex<Option<oneshot::Sender<()>>>>;

pub struct TauriBrowserPort {
    app: AppHandle,
    /// 串行化页面抽取，避免并发导航互相覆盖。
    op_lock: tokio::sync::Mutex<()>,
    next_req_id: AtomicU64,
    pending_result: PendingResult,
    pending_load: PendingLoad,
}

impl TauriBrowserPort {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            op_lock: tokio::sync::Mutex::new(()),
            next_req_id: AtomicU64::new(1),
            pending_result: Arc::new(Mutex::new(None)),
            pending_load: Arc::new(Mutex::new(None)),
        }
    }

    fn clear_pending(&self) {
        if let Ok(mut guard) = self.pending_result.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.pending_load.lock() {
            *guard = None;
        }
    }
}

#[async_trait]
impl BrowserPort for TauriBrowserPort {
    async fn open_login(&self, url: &str) -> Result<(), SourceError> {
        let parsed =
            Url::parse(url).map_err(|e| SourceError::Browser(format!("invalid login url: {e}")))?;

        if let Some(existing) = self.app.get_webview_window(LOGIN_WINDOW_LABEL) {
            let _ = existing.navigate(parsed);
            let _ = existing.show();
            let _ = existing.set_focus();
            return Ok(());
        }

        WebviewWindowBuilder::new(&self.app, LOGIN_WINDOW_LABEL, WebviewUrl::External(parsed))
            .title("登录招聘平台（由你本人操作）")
            .inner_size(1100.0, 760.0)
            .visible(true)
            .build()
            .map_err(|e| SourceError::Browser(format!("failed to open login window: {e}")))?;

        Ok(())
    }

    async fn open_job_page(&self, url: &str, title: Option<&str>) -> Result<(), SourceError> {
        let parsed =
            Url::parse(url).map_err(|e| SourceError::Browser(format!("invalid job url: {e}")))?;
        if parsed.scheme() != "https" {
            return Err(SourceError::Browser(
                "only https job URLs can be opened".into(),
            ));
        }

        // 移动端（Android / iOS）：交由系统 App Link / Intent 调起招聘平台原生 App
        // （例如 BOSS 直聘 / 中华英才网 App，未安装时自动回退至系统浏览器）。
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            use tauri_plugin_opener::OpenerExt;
            let _ = title;
            self.app
                .opener()
                .open_url(parsed.as_str(), None::<&str>)
                .map_err(|e| SourceError::Browser(format!("failed to launch platform app: {e}")))?;
            return Ok(());
        }

        // 桌面端（macOS / Windows / Linux）：在 JobFinder 内置浏览器窗口打开，
        // 与「登录账号」共享 WebView 会话 Cookie，无需在外部浏览器重复登录，且零 Tauri IPC 权限。
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let win_title = title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("原平台职位页 — JobFinder 内置浏览器");

            if let Some(existing) = self.app.get_webview_window(BROWSE_WINDOW_LABEL) {
                let _ = existing.set_title(win_title);
                existing
                    .navigate(parsed)
                    .map_err(|e| SourceError::Browser(format!("navigate job page failed: {e}")))?;
                let _ = existing.unminimize();
                let _ = existing.show();
                let _ = existing.set_focus();
                return Ok(());
            }

            WebviewWindowBuilder::new(&self.app, BROWSE_WINDOW_LABEL, WebviewUrl::External(parsed))
                .title(win_title)
                .inner_size(1220.0, 820.0)
                .visible(true)
                .build()
                .map_err(|e| SourceError::Browser(format!("failed to open job browser: {e}")))?;

            Ok(())
        }
    }

    async fn load_and_extract(&self, url: &str, script: &str) -> Result<String, SourceError> {
        let _guard = self.op_lock.lock().await;
        let parsed =
            Url::parse(url).map_err(|e| SourceError::Browser(format!("invalid url: {e}")))?;

        let (load_tx, load_rx) = oneshot::channel::<()>();
        if let Ok(mut slot) = self.pending_load.lock() {
            *slot = Some(load_tx);
        }

        let win = if let Some(existing) = self.app.get_webview_window(EXTRACT_WINDOW_LABEL) {
            existing
                .navigate(parsed)
                .map_err(|e| SourceError::Browser(format!("navigate failed: {e}")))?;
            existing
        } else {
            let result_slot = self.pending_result.clone();
            let load_slot = self.pending_load.clone();

            WebviewWindowBuilder::new(
                &self.app,
                EXTRACT_WINDOW_LABEL,
                WebviewUrl::External(parsed),
            )
            .title("JobFinder 招聘页面")
            .inner_size(1180.0, 800.0)
            .visible(false)
            .on_page_load(move |_window, payload| {
                if matches!(payload.event(), PageLoadEvent::Finished)
                    && let Ok(mut slot) = load_slot.lock()
                    && let Some(tx) = slot.take()
                {
                    let _ = tx.send(());
                }
            })
            .on_document_title_changed(move |window, title| {
                let step = match result_slot.lock() {
                    Ok(mut slot) => handle_chunk_title(&mut slot, &title),
                    Err(_) => ChunkStep::Ignored,
                };
                match step {
                    ChunkStep::NeedNext { req_id, next_idx } => {
                        let _ = window.eval(format!(
                            "window.__jfSendChunk && window.__jfSendChunk({req_id}, {next_idx});"
                        ));
                    }
                    ChunkStep::Done { req_id } => {
                        let _ = window.eval(format!(
                            "if (window.__jfChunks) delete window.__jfChunks[{req_id}]; document.title = 'JobFinder';"
                        ));
                    }
                    ChunkStep::Ignored => {}
                }
            })
            .build()
            .map_err(|e| SourceError::Browser(format!("failed to create browser window: {e}")))?
        };

        // 等待文档加载完成（最长 10 秒，超时后仍尝试读取已渲染 DOM）
        let _ = tokio::time::timeout(Duration::from_secs(10), load_rx).await;

        let req_id = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        let (res_tx, res_rx) = oneshot::channel::<String>();
        if let Ok(mut slot) = self.pending_result.lock() {
            *slot = Some(ChunkTransfer {
                req_id,
                expected_idx: 0,
                total: None,
                buffer: String::new(),
                sender: res_tx,
            });
        }

        // SPA 页面在 onload 后常需额外异步渲染（职位卡片 / 详情 / 验证码），
        // 在页面内按 500ms 轮询至多 6 秒，拿到结果后按 Unicode 码点切片，
        // 由 Rust 端逐片 ACK 拉取，彻底避免 macOS WKWebView 截断长 document.title。
        let wrapped_js = format!(
            r#"(function() {{
  var prefix = {prefix:?};
  var reqId = {req_id};
  var chunkSize = {chunk_chars};
  window.__jfChunks = window.__jfChunks || {{}};
  window.__jfSendChunk = function(id, idx) {{
    var parts = window.__jfChunks[id];
    if (!parts || idx < 0 || idx >= parts.length) return;
    document.title = prefix + id + ":" + idx + "/" + parts.length + ":" + parts[idx];
  }};
  function dispatch(raw) {{
    var chars = Array.from(String(raw));
    var parts = [];
    for (var i = 0; i < chars.length; i += chunkSize) {{
      parts.push(chars.slice(i, i + chunkSize).join(""));
    }}
    if (parts.length === 0) parts.push("");
    window.__jfChunks[reqId] = parts;
    window.__jfSendChunk(reqId, 0);
  }}
  var attempts = 0;
  var maxAttempts = 14;
  var scrollRounds = 0;
  var lastJobCount = 0;
  function scrollForMore() {{
    window.scrollTo(0, document.body.scrollHeight);
    var containers = document.querySelectorAll(".rec-job-list, .search-job-result, .job-list-container");
    for (var i = 0; i < containers.length; i++) {{
      containers[i].scrollTop = containers[i].scrollHeight;
    }}
  }}
  function isReady(raw) {{
    try {{
      var p = JSON.parse(raw);
      if (p.challenge || p.logged_out || p.logged_in === true) return true;
      if (typeof p.description === "string" && p.description.trim().length > 0) return true;
      if (typeof p.title === "string" && p.title.length > 0 && attempts >= 4) return true;
      if (Array.isArray(p.jobs) && p.jobs.length > 0) {{
        // 针对无限滚动列表（如 BOSS 直聘默认首屏仅 15 条），温和向下滚动最多 2 次加载约 30 条
        if (p.jobs.length < 28 && scrollRounds < 2 && p.jobs.length !== lastJobCount) {{
          lastJobCount = p.jobs.length;
          scrollRounds += 1;
          scrollForMore();
          return false;
        }}
        return true;
      }}
      var txt = (document.body && document.body.innerText) || "";
      if (/没有找到|暂无相关|换个关键词/.test(txt)) return true;
    }} catch (_) {{}}
    return false;
  }}
  function runOnce() {{
    attempts += 1;
    var raw;
    try {{
      raw = String(({script}));
    }} catch (e) {{
      dispatch(JSON.stringify({{ error: String(e) }}));
      return;
    }}
    if (isReady(raw) || attempts >= maxAttempts) {{
      dispatch(raw);
    }} else {{
      setTimeout(runOnce, scrollRounds > 0 ? 1100 : 500);
    }}
  }}
  runOnce();
}})();"#,
            prefix = TITLE_PREFIX,
            req_id = req_id,
            chunk_chars = CHUNK_CHARS,
            script = script.trim(),
        );

        if let Err(e) = win.eval(&wrapped_js) {
            self.clear_pending();
            return Err(SourceError::Browser(format!(
                "eval extract script failed: {e}"
            )));
        }

        let extracted = match tokio::time::timeout(Duration::from_secs(20), res_rx).await {
            Ok(Ok(payload)) => payload,
            _ => {
                self.clear_pending();
                let _ = win.show();
                let _ = win.set_focus();
                return Err(SourceError::Browser(
                    "等待页面加载超时，已为你打开招聘平台窗口，请确认网络正常或完成登录/验证后重试"
                        .into(),
                ));
            }
        };

        // 检测到验证码 / 风控时，展示窗口交由用户本人处理
        if extracted.contains("\"challenge\":true") || extracted.contains("\"challenge\": true") {
            let _ = win.show();
            let _ = win.set_focus();
        }

        Ok(extracted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassembles_multi_chunk_utf8_payload_in_order() {
        let (tx, mut rx) = oneshot::channel();
        let mut slot = Some(ChunkTransfer {
            req_id: 7,
            expected_idx: 0,
            total: None,
            buffer: String::new(),
            sender: tx,
        });

        // 忽略无关标题与错误 req_id
        assert!(matches!(
            handle_chunk_title(&mut slot, "BOSS直聘"),
            ChunkStep::Ignored
        ));
        assert!(matches!(
            handle_chunk_title(&mut slot, "__JF_EXTRACT__:99:0/2:abc"),
            ChunkStep::Ignored
        ));

        // 乱序分片应忽略
        assert!(matches!(
            handle_chunk_title(&mut slot, "__JF_EXTRACT__:7:1/3:world"),
            ChunkStep::Ignored
        ));

        // 按序 3 片拼接（包含冒号与中文）
        assert!(matches!(
            handle_chunk_title(&mut slot, "__JF_EXTRACT__:7:0/3:{\"title\":\"Rust"),
            ChunkStep::NeedNext {
                req_id: 7,
                next_idx: 1
            }
        ));
        assert!(matches!(
            handle_chunk_title(
                &mut slot,
                "__JF_EXTRACT__:7:1/3: 后端工程师\",\"url\":\"https://a:b"
            ),
            ChunkStep::NeedNext {
                req_id: 7,
                next_idx: 2
            }
        ));
        assert!(matches!(
            handle_chunk_title(&mut slot, "__JF_EXTRACT__:7:2/3:/c\"}"),
            ChunkStep::Done { req_id: 7 }
        ));

        assert!(slot.is_none());
        let full = rx.try_recv().expect("payload must arrive");
        assert_eq!(
            full,
            "{\"title\":\"Rust 后端工程师\",\"url\":\"https://a:b/c\"}"
        );
    }
}
