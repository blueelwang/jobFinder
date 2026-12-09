//! Tauri 2 壳层入口。
//!
//! 约束：本文件只做参数转发与平台壳初始化，不编写业务逻辑（ARCHITECTURE 第 9 节）。

use jf_ai::ProviderInfo;
use jf_app::{AppFacade, AppInfo};
use tauri::State;

#[tauri::command]
fn app_info(app: State<'_, AppFacade>) -> AppInfo {
    app.app_info()
}

#[tauri::command]
fn ai_list_providers(app: State<'_, AppFacade>) -> Vec<ProviderInfo> {
    app.ai_list_providers()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let facade = AppFacade::init().expect("failed to initialize JobFinder core");

    tauri::Builder::default()
        .manage(facade)
        .invoke_handler(tauri::generate_handler![app_info, ai_list_providers])
        .run(tauri::generate_context!())
        .expect("error while running JobFinder");
}
