//! 基于 Tauri 2 WebView 的合规 `BrowserPort` 实现（ARCHITECTURE 第 7.2、11 节）。
//!
//! 关键安全与合规边界：
//! - 外部招聘平台窗口不授予任何 Tauri IPC 权限（capabilities 仅绑定 `"main"` 窗口）。
//! - 通过 `WebviewWindowBuilder::on_document_title_changed` 接收页面只读抽取结果，
//!   不使用 `unsafe`，不受目标站点 CSP 限制，且不暴露任何 IPC 给外部页面。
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
const EXTRACT_WINDOW_LABEL: &str = "source-extract";
const TITLE_PREFIX: &str = "__JF_EXTRACT__:";

type PendingResult = Arc<Mutex<Option<(u64, oneshot::Sender<String>)>>>;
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
            .on_document_title_changed(move |_window, title| {
                if let Some(rest) = title.strip_prefix(TITLE_PREFIX)
                    && let Some((id_str, payload)) = rest.split_once(':')
                    && let Ok(id) = id_str.parse::<u64>()
                    && let Ok(mut slot) = result_slot.lock()
                    && slot.as_ref().is_some_and(|(expected, _)| *expected == id)
                    && let Some((_, tx)) = slot.take()
                {
                    let _ = tx.send(payload.to_string());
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
            *slot = Some((req_id, res_tx));
        }

        // SPA 页面在 onload 后常需额外异步渲染（职位卡片 / 详情 / 验证码），
        // 在页面内按 500ms 轮询至多 6 秒，拿到有效结果后通过 document.title 立即回传。
        let wrapped_js = format!(
            r#"(function() {{
  var prefix = {prefix:?} + "{req_id}:";
  var attempts = 0;
  var maxAttempts = 12;
  function isReady(raw) {{
    try {{
      var p = JSON.parse(raw);
      if (p.challenge || p.logged_out || p.logged_in === true) return true;
      if (Array.isArray(p.jobs) && p.jobs.length > 0) return true;
      if (typeof p.title === "string" && p.title.length > 0) return true;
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
      raw = JSON.stringify({{ error: String(e) }});
      document.title = prefix + raw;
      return;
    }}
    if (isReady(raw) || attempts >= maxAttempts) {{
      document.title = prefix + raw;
    }} else {{
      setTimeout(runOnce, 500);
    }}
  }}
  runOnce();
}})();"#,
            prefix = TITLE_PREFIX,
            req_id = req_id,
            script = script.trim(),
        );

        if let Err(e) = win.eval(&wrapped_js) {
            self.clear_pending();
            return Err(SourceError::Browser(format!(
                "eval extract script failed: {e}"
            )));
        }

        let extracted = match tokio::time::timeout(Duration::from_secs(15), res_rx).await {
            Ok(Ok(payload)) => payload,
            _ => {
                self.clear_pending();
                // 超时时展示窗口，方便用户直观看到是否卡在验证码或登录页
                let _ = win.show();
                let _ = win.set_focus();
                return Err(SourceError::Browser(
                    "等待页面加载超时，已为你打开招聘平台窗口，请确认网络正常或完成登录/验证后重试"
                        .into(),
                ));
            }
        };

        // 复位标题，避免干扰下一次导航
        let _ = win.eval("document.title = 'JobFinder';");

        // 检测到验证码 / 风控时，展示窗口交由用户本人处理
        if extracted.contains("\"challenge\":true") || extracted.contains("\"challenge\": true") {
            let _ = win.show();
            let _ = win.set_focus();
        }

        Ok(extracted)
    }
}
