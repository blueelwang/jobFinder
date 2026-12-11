//! Tauri 2 壳层入口。
//!
//! 约束：本文件只做参数转发与平台壳初始化，不编写业务逻辑（ARCHITECTURE 第 9 节）。

mod browser_port;
mod secret_store;

use std::sync::Arc;

use jf_ai::{ModelOption, ProviderInfo, TestResult};
use jf_app::{
    AppErrorPayload, AppFacade, AppInfo, FetchModelsInput, ImportResumeFileInput,
    ImportResumeOutput, ImportResumeTextInput, JobAnalyzeInput, JobInsightResponse, JobListFilter,
    JobMarkInput, JobSearchInput, JobSearchResponse, ManualJobInput, QuizGenerateInput,
    QuizSubmitInput, ResumeReviewInput, ResumeReviewResponse, SaveConfigInput, SkillMapInput,
    TestConnectionInput, UpdateResumeInput, ValidateKeyResult,
};
use jf_core::ai::AiConfigRecord;
use jf_core::features::{JobMark, QuizAttemptReport, QuizRecord, ScoredJob, SkillMapReport};
use jf_core::ports::SessionStatus;
use jf_core::profile::{ResumeVersion, UserPreferences, UserProfile};
use jf_sources::SourceDescriptor;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
fn app_info(app: State<'_, AppFacade>) -> AppInfo {
    app.app_info()
}

// ---------- ai-gateway ----------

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

// ---------- profile ----------

#[tauri::command]
fn profile_get(app: State<'_, AppFacade>) -> Result<UserProfile, AppErrorPayload> {
    app.profile_get()
}

#[tauri::command]
fn prefs_set(
    app: State<'_, AppFacade>,
    prefs: UserPreferences,
) -> Result<UserProfile, AppErrorPayload> {
    app.prefs_set(prefs)
}

#[tauri::command]
async fn profile_import_resume_file(
    app_handle: AppHandle,
    app: State<'_, AppFacade>,
    input: ImportResumeFileInput,
) -> Result<ImportResumeOutput, AppErrorPayload> {
    app.profile_import_resume_file_with_progress(input, move |progress| {
        let _ = app_handle.emit("resume-import-progress", &progress);
    })
    .await
}

#[tauri::command]
async fn profile_import_resume_text(
    app_handle: AppHandle,
    app: State<'_, AppFacade>,
    input: ImportResumeTextInput,
) -> Result<ImportResumeOutput, AppErrorPayload> {
    app.profile_import_resume_text_with_progress(input, move |progress| {
        let _ = app_handle.emit("resume-import-progress", &progress);
    })
    .await
}

#[tauri::command]
fn profile_update_resume(
    app: State<'_, AppFacade>,
    input: UpdateResumeInput,
) -> Result<ResumeVersion, AppErrorPayload> {
    app.profile_update_resume(input)
}

// ---------- job-source & job-list ----------

#[tauri::command]
fn source_list(app: State<'_, AppFacade>) -> Vec<SourceDescriptor> {
    app.source_list()
}

#[tauri::command]
async fn source_login(app: State<'_, AppFacade>, source_id: String) -> Result<(), AppErrorPayload> {
    app.source_login(&source_id).await
}

#[tauri::command]
async fn source_session(
    app: State<'_, AppFacade>,
    source_id: String,
) -> Result<SessionStatus, AppErrorPayload> {
    app.source_session(&source_id).await
}

#[tauri::command]
async fn jobs_search(
    app: State<'_, AppFacade>,
    input: JobSearchInput,
) -> Result<JobSearchResponse, AppErrorPayload> {
    app.jobs_search(input).await
}

#[tauri::command]
fn jobs_list_cached(
    app: State<'_, AppFacade>,
    filter: JobListFilter,
) -> Result<Vec<ScoredJob>, AppErrorPayload> {
    app.jobs_list_cached(filter)
}

#[tauri::command]
fn jobs_import_manual(
    app: State<'_, AppFacade>,
    input: ManualJobInput,
) -> Result<ScoredJob, AppErrorPayload> {
    app.jobs_import_manual(input)
}

#[tauri::command]
async fn job_detail(
    app: State<'_, AppFacade>,
    job_id: String,
    refresh_remote: bool,
) -> Result<ScoredJob, AppErrorPayload> {
    app.job_detail(&job_id, refresh_remote).await
}

#[tauri::command]
fn job_mark(
    app: State<'_, AppFacade>,
    input: JobMarkInput,
) -> Result<Vec<JobMark>, AppErrorPayload> {
    app.job_mark(input)
}

#[tauri::command]
async fn job_open_in_platform(
    app: State<'_, AppFacade>,
    job_id: String,
) -> Result<(), AppErrorPayload> {
    app.job_open_in_platform(&job_id).await
}

// ---------- resume-review & job-insight ----------

#[tauri::command]
async fn resume_review(
    app_handle: AppHandle,
    app: State<'_, AppFacade>,
    input: ResumeReviewInput,
) -> Result<ResumeReviewResponse, AppErrorPayload> {
    app.resume_review_with_progress(input, move |progress| {
        let _ = app_handle.emit("resume-review-progress", &progress);
    })
    .await
}

#[tauri::command]
fn resume_review_history(
    app: State<'_, AppFacade>,
) -> Result<Vec<ResumeReviewResponse>, AppErrorPayload> {
    app.resume_review_history()
}

#[tauri::command]
async fn job_analyze(
    app_handle: AppHandle,
    app: State<'_, AppFacade>,
    input: JobAnalyzeInput,
) -> Result<JobInsightResponse, AppErrorPayload> {
    app.job_analyze_with_progress(input, move |progress| {
        let _ = app_handle.emit("job-analyze-progress", &progress);
    })
    .await
}

#[tauri::command]
fn job_insight_latest(
    app: State<'_, AppFacade>,
    job_id: String,
) -> Result<Option<JobInsightResponse>, AppErrorPayload> {
    app.job_insight_latest(&job_id)
}

// ---------- skill-map ----------

#[tauri::command]
async fn skill_map_generate(
    app_handle: AppHandle,
    app: State<'_, AppFacade>,
    input: SkillMapInput,
) -> Result<SkillMapReport, AppErrorPayload> {
    app.skill_map_generate_with_progress(input, move |progress| {
        let _ = app_handle.emit("skill-map-progress", &progress);
    })
    .await
}

#[tauri::command]
fn skill_map_list(app: State<'_, AppFacade>) -> Result<Vec<SkillMapReport>, AppErrorPayload> {
    app.skill_map_list()
}

// ---------- skill-quiz ----------

#[tauri::command]
async fn quiz_generate(
    app: State<'_, AppFacade>,
    input: QuizGenerateInput,
) -> Result<QuizRecord, AppErrorPayload> {
    app.quiz_generate(input).await
}

#[tauri::command]
fn quiz_list(app: State<'_, AppFacade>) -> Result<Vec<QuizRecord>, AppErrorPayload> {
    app.quiz_list()
}

#[tauri::command]
async fn quiz_submit(
    app: State<'_, AppFacade>,
    input: QuizSubmitInput,
) -> Result<QuizAttemptReport, AppErrorPayload> {
    app.quiz_submit(input).await
}

#[tauri::command]
fn quiz_attempts(
    app: State<'_, AppFacade>,
    quiz_id: Option<String>,
) -> Result<Vec<QuizAttemptReport>, AppErrorPayload> {
    app.quiz_attempts(quiz_id.as_deref())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let db_path = data_dir.join("jobfinder.sqlite");
            let secrets = secret_store::create_secret_store(&data_dir);
            let browser = Arc::new(browser_port::TauriBrowserPort::new(app.handle().clone()));
            let facade = AppFacade::init_sqlite(&db_path, secrets, browser)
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
            ai_delete_config,
            profile_get,
            prefs_set,
            profile_import_resume_file,
            profile_import_resume_text,
            profile_update_resume,
            source_list,
            source_login,
            source_session,
            jobs_search,
            jobs_list_cached,
            jobs_import_manual,
            job_detail,
            job_mark,
            job_open_in_platform,
            resume_review,
            resume_review_history,
            job_analyze,
            job_insight_latest,
            skill_map_generate,
            skill_map_list,
            quiz_generate,
            quiz_list,
            quiz_submit,
            quiz_attempts
        ])
        .run(tauri::generate_context!())
        .expect("error while running JobFinder");
}
