//! 基于 Tauri 2 WebView 的合规 `BrowserPort` 实现（ARCHITECTURE 第 7.2、11 节）。
//!
//! 关键安全与合规边界：
//! - 外部招聘平台窗口不授予任何 Tauri IPC 权限（capabilities 仅绑定 `"main"` 窗口）。
//! - 仅在用户本人登录的会话中打开正常网页并读取页面已渲染内容。
//! - 检测到验证码 / 风控（`challenge: true`）时自动将窗口前置，交由用户本人处理，不做任何绕过。

use std::time::Duration;

use async_trait::async_trait;
use jf_core::ports::{BrowserPort, SourceError};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const LOGIN_WINDOW_LABEL: &str = "source-login";
const EXTRACT_WINDOW_LABEL: &str = "source-extract";
const TITLE_PREFIX: &str = "__JF_EXTRACT__:";

pub struct TauriBrowserPort {
    app: AppHandle,
}

impl TauriBrowserPort {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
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
        let parsed =
            Url::parse(url).map_err(|e| SourceError::Browser(format!("invalid url: {e}")))?;

        let win = if let Some(existing) = self.app.get_webview_window(EXTRACT_WINDOW_LABEL) {
            existing
                .navigate(parsed)
                .map_err(|e| SourceError::Browser(format!("navigate failed: {e}")))?;
            existing
        } else {
            WebviewWindowBuilder::new(
                &self.app,
                EXTRACT_WINDOW_LABEL,
                WebviewUrl::External(parsed),
            )
            .title("JobFinder 招聘页面")
            .inner_size(1100.0, 760.0)
            .visible(false)
            .build()
            .map_err(|e| SourceError::Browser(format!("failed to create browser window: {e}")))?
        };

        // 等待页面首屏渲染完成（正常人浏览节奏）
        tokio::time::sleep(Duration::from_millis(2600)).await;

        let wrapped_js = format!(
            "(function(){{ try {{ var res = ({script}); document.title = {prefix:?} + String(res); }} catch (e) {{ document.title = {prefix:?} + JSON.stringify({{ error: String(e) }}); }} }})();",
            script = script.trim(),
            prefix = TITLE_PREFIX,
        );

        win.eval(&wrapped_js)
            .map_err(|e| SourceError::Browser(format!("eval extract script failed: {e}")))?;

        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if let Ok(title) = win.title()
                && let Some(payload) = title.strip_prefix(TITLE_PREFIX)
            {
                let result = payload.to_string();
                // 复位标题，避免下一次误读旧值
                let _ = win.eval("document.title = 'JobFinder';");

                // 检测到验证码 / 风控时，展示窗口交由用户本人处理
                if result.contains("\"challenge\":true") || result.contains("\"challenge\": true") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                return Ok(result);
            }
        }

        Err(SourceError::Browser(
            "等待页面加载超时，请确认网络正常或先点击「登录账号」".into(),
        ))
    }
}
