//! Tauri 2 壳层入口。
//!
//! 约束：本文件只做参数转发与平台壳初始化，不编写业务逻辑（ARCHITECTURE 第 9 节）。

mod secret_store;

use jf_ai::{ModelOption, ProviderInfo, TestResult};
use jf_app::{
    AppErrorPayload, AppFacade, AppInfo, FetchModelsInput, SaveConfigInput, TestConnectionInput,
    ValidateKeyResult,
};
use jf_core::ai::AiConfigRecord;
use tauri::{Manager, State};

#[tauri::command]
fn app_info(app: State<'_, AppFacade>) -> AppInfo {
    app.app_info()
}

#[tauri::command]
fn ai_list_providers(app: State<'_, AppFacade>) -> Vec<ProviderInfo> {
    app.ai_list_providers()
}

#[tauri::command]
fn ai_list_configs(app: State<'_, AppFacade>) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
    app.ai_list_configs()
}

#[tauri::command]
fn ai_validate_key_format(
    app: State<'_, AppFacade>,
    provider_id: String,
    api_key: String,
) -> Result<ValidateKeyResult, AppErrorPayload> {
    app.ai_validate_key_format(&provider_id, &api_key)
}

#[tauri::command]
async fn ai_fetch_models(
    app: State<'_, AppFacade>,
    input: FetchModelsInput,
) -> Result<Vec<ModelOption>, AppErrorPayload> {
    app.ai_fetch_models(input).await
}

#[tauri::command]
async fn ai_test_connection(
    app: State<'_, AppFacade>,
    input: TestConnectionInput,
) -> Result<TestResult, AppErrorPayload> {
    app.ai_test_connection(input).await
}

#[tauri::command]
fn ai_save_config(
    app: State<'_, AppFacade>,
    input: SaveConfigInput,
) -> Result<AiConfigRecord, AppErrorPayload> {
    app.ai_save_config(input)
}

#[tauri::command]
fn ai_set_default_config(
    app: State<'_, AppFacade>,
    config_id: String,
) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
    app.ai_set_default_config(&config_id)
}

#[tauri::command]
fn ai_delete_config(
    app: State<'_, AppFacade>,
    config_id: String,
) -> Result<Vec<AiConfigRecord>, AppErrorPayload> {
    app.ai_delete_config(&config_id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let db_path = data_dir.join("jobfinder.sqlite");
            let secrets = secret_store::create_secret_store();
            let facade = AppFacade::init_sqlite(&db_path, secrets)
                .expect("failed to initialize JobFinder core");
            app.manage(facade);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            ai_list_providers,
            ai_list_configs,
            ai_validate_key_format,
            ai_fetch_models,
            ai_test_connection,
            ai_save_config,
            ai_set_default_config,
            ai_delete_config
        ])
        .run(tauri::generate_context!())
        .expect("error while running JobFinder");
}
