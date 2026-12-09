//! 简历导入、脱敏、AI 结构化解析与求职偏好服务（PRD 4.0）。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jf_ai::prompts::{RESUME_PARSE_SYSTEM, RESUME_PARSE_VERSION};
use jf_ai::{ChatMessage, ChatRequest, chat_json};
use jf_core::profile::{
    ProfileRepository, ResumeFormat, ResumeVersion, StructuredResume, UserPreferences, UserProfile,
};
use jf_resume::{
    RedactCounts, extract_basic_structured, extract_from_path, normalize_plain_text, redact_pii,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ai_service::AiService;
use crate::error::AppErrorPayload;

const AI_PARSE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_AI_RESUME_CHARS: usize = 16_000;

/// 实时推送给前端的简历导入与解析进度。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeImportProgress {
    /// `"extracting"` | `"redacting"` | `"ai_parsing"` | `"saving"` | `"done"` | `"error"`
    pub stage: String,
    pub percent: u8,
    pub message: String,
}

impl ResumeImportProgress {
    pub fn new(stage: impl Into<String>, percent: u8, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            percent: percent.min(100),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResumeTextInput {
    pub raw_text: String,
    #[serde(default)]
    pub format: Option<ResumeFormat>,
    pub file_name: Option<String>,
    #[serde(default = "default_true")]
    pub parse_with_ai: bool,
    pub redact_pii: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResumeFileInput {
    pub path: String,
    #[serde(default = "default_true")]
    pub parse_with_ai: bool,
    pub redact_pii: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResumeOutput {
    pub resume: ResumeVersion,
    pub ai_parsed: bool,
    pub redacted_counts: RedactCounts,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateResumeInput {
    pub resume_id: String,
    pub structured: StructuredResume,
    pub redact_pii: Option<bool>,
}

fn default_true() -> bool {
    true
}

pub struct ProfileService {
    repo: Arc<dyn ProfileRepository>,
    ai: Arc<AiService>,
}

impl ProfileService {
    pub fn new(repo: Arc<dyn ProfileRepository>, ai: Arc<AiService>) -> Self {
        Self { repo, ai }
    }

    pub fn get_profile(&self) -> Result<UserProfile, AppErrorPayload> {
        Ok(self.repo.get_default()?)
    }

    pub fn save_preferences(&self, prefs: UserPreferences) -> Result<UserProfile, AppErrorPayload> {
        let profile = self.repo.get_default()?;
        self.repo.save_preferences(&profile.id, &prefs)?;
        Ok(self.repo.get_default()?)
    }

    pub async fn import_resume_file(
        &self,
        input: ImportResumeFileInput,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.import_resume_file_with_progress(input, |_| {}).await
    }

    pub async fn import_resume_file_with_progress(
        &self,
        input: ImportResumeFileInput,
        on_progress: impl Fn(ResumeImportProgress) + Send + Sync,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        let path_buf = PathBuf::from(&input.path);
        let file_name = path_buf
            .file_name()
            .and_then(|s| s.to_str())
            .map(ToOwned::to_owned);

        on_progress(ResumeImportProgress::new(
            "extracting",
            15,
            format!(
                "正在读取文件并抽取简历正文（{}）...",
                file_name.as_deref().unwrap_or("简历文件")
            ),
        ));

        let path_for_task = path_buf.clone();
        let extracted = tokio::task::spawn_blocking(move || extract_from_path(&path_for_task))
            .await
            .map_err(|e| {
                AppErrorPayload::new("resume.extract_failed", format!("解析任务异常: {e}"))
            })?
            .map_err(|e| {
                let err = AppErrorPayload::new("resume.extract_failed", e.to_string());
                on_progress(ResumeImportProgress::new("error", 100, err.message.clone()));
                err
            })?;

        let (format, raw_text) = extracted;

        self.import_resume_text_with_progress(
            ImportResumeTextInput {
                raw_text,
                format: Some(format),
                file_name,
                parse_with_ai: input.parse_with_ai,
                redact_pii: input.redact_pii,
            },
            on_progress,
        )
        .await
    }

    pub async fn import_resume_text(
        &self,
        input: ImportResumeTextInput,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        self.import_resume_text_with_progress(input, |_| {}).await
    }

    pub async fn import_resume_text_with_progress(
        &self,
        input: ImportResumeTextInput,
        on_progress: impl Fn(ResumeImportProgress) + Send + Sync,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        let normalized = normalize_plain_text(&input.raw_text);
        if normalized.is_empty() {
            let err = AppErrorPayload::new("core.invalid_input", "简历内容不能为空");
            on_progress(ResumeImportProgress::new("error", 100, err.message.clone()));
            return Err(err);
        }

        let char_count = normalized.chars().count();
        let profile = self.repo.get_default()?;
        let should_redact = input.redact_pii.unwrap_or(profile.preferences.redact_pii);

        on_progress(ResumeImportProgress::new(
            "redacting",
            35,
            format!(
                "正文抽取完成（共 {char_count} 字），{}...",
                if should_redact {
                    "正在本地脱敏手机号/邮箱/证件号/姓名"
                } else {
                    "准备下一步处理"
                }
            ),
        ));

        let redact_report = if should_redact {
            redact_pii(&normalized, None)
        } else {
            jf_resume::RedactReport {
                redacted_text: normalized.clone(),
                counts: RedactCounts::default(),
            }
        };

        let basic_fallback = extract_basic_structured(&normalized, input.file_name.as_deref());
        let mut structured = basic_fallback.clone();
        let mut ai_parsed = false;
        let mut warning = None;

        if input.parse_with_ai {
            match self.ai.resolve_default_provider() {
                Ok((provider, model_id, provider_info)) => {
                    on_progress(ResumeImportProgress::new(
                        "ai_parsing",
                        55,
                        format!(
                            "正在调用 AI 模型（{model_id}）提取结构化经历与技能（最长等待 {} 秒）...",
                            AI_PARSE_TIMEOUT.as_secs()
                        ),
                    ));

                    let ai_input: String = redact_report
                        .redacted_text
                        .chars()
                        .take(MAX_AI_RESUME_CHARS)
                        .collect();

                    let req = ChatRequest {
                        model: model_id,
                        messages: vec![
                            ChatMessage::system(RESUME_PARSE_SYSTEM),
                            ChatMessage::user(format!(
                                "提示词版本：{RESUME_PARSE_VERSION}\n\n请解析以下简历正文：\n\n{ai_input}"
                            )),
                        ],
                        max_tokens: Some(4096),
                        temperature: Some(0.1),
                        json_mode: true,
                    };

                    match tokio::time::timeout(
                        AI_PARSE_TIMEOUT,
                        chat_json::<StructuredResume>(provider.as_ref(), req),
                    )
                    .await
                    {
                        Ok(Ok((mut parsed, _))) => {
                            merge_basic_fallback(&mut parsed, &basic_fallback);
                            structured = parsed;
                            ai_parsed = true;
                        }
                        Ok(Err(e)) => {
                            let payload = AppErrorPayload::from_ai(&e, Some(&provider_info));
                            let reason: String = payload.message.chars().take(120).collect();
                            warning = Some(format!(
                                "已通过本地基础提取填充关键字段并保存简历原文，但 AI 结构化解析未成功（{}：{}），你可以点击「用 AI 重新解析」或更换模型重试",
                                payload.code, reason
                            ));
                        }
                        Err(_) => {
                            warning = Some(format!(
                                "已通过本地基础提取填充关键字段并保存简历原文，但 AI 结构化解析超过 {} 秒超时（可能是当前模型响应过慢或为推理模型），你可直接修改下方字段或换用更快的模型重试",
                                AI_PARSE_TIMEOUT.as_secs()
                            ));
                        }
                    }
                }
                Err(err) => {
                    warning = Some(match err.code.as_str() {
                        "ai.not_configured" => {
                            "尚未配置 AI 模型，已保存简历原文，配置模型后可一键解析".into()
                        }
                        "secret.store_error" | "ai.auth" => format!(
                            "已保存简历原文，但无法读取已配置的模型 API Key（{}）。这通常发生在开发版重新编译后系统钥匙串拒绝旧授权；请前往「模型配置」点击编辑重新保存一次 API Key，然后点击下方「用 AI 重新解析」。",
                            err.message
                        ),
                        _ => format!(
                            "已保存简历原文，但初始化已配置的 AI 模型失败（{}：{}），请检查「模型配置」后重试",
                            err.code, err.message
                        ),
                    });
                }
            }
        }

        on_progress(ResumeImportProgress::new(
            "saving",
            85,
            "正在将简历档案保存到本地数据库...",
        ));

        let now = now_unix();
        let resume = ResumeVersion {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id,
            file_name: input.file_name,
            format: input.format.unwrap_or(ResumeFormat::PlainText),
            raw_text: normalized,
            structured,
            redact_pii: should_redact,
            created_at: now,
            updated_at: now,
        };
        self.repo.save_resume(&resume)?;

        on_progress(ResumeImportProgress::new(
            "done",
            100,
            if ai_parsed {
                "简历导入并完成 AI 结构化解析！"
            } else {
                "简历原文已导入并保存！"
            },
        ));

        Ok(ImportResumeOutput {
            resume,
            ai_parsed,
            redacted_counts: redact_report.counts,
            warning,
        })
    }

    pub fn update_resume(
        &self,
        input: UpdateResumeInput,
    ) -> Result<ResumeVersion, AppErrorPayload> {
        let profile = self.repo.get_default()?;
        let resumes = self.repo.list_resumes(&profile.id)?;
        let mut target = resumes
            .into_iter()
            .find(|r| r.id == input.resume_id)
            .ok_or_else(|| {
                AppErrorPayload::new("core.not_found", format!("resume {}", input.resume_id))
            })?;

        target.structured = input.structured;
        if let Some(r) = input.redact_pii {
            target.redact_pii = r;
        }
        target.updated_at = now_unix();
        self.repo.save_resume(&target)?;
        Ok(target)
    }
}

fn merge_basic_fallback(parsed: &mut StructuredResume, basic: &StructuredResume) {
    if parsed.years_of_experience == 0 && basic.years_of_experience > 0 {
        parsed.years_of_experience = basic.years_of_experience;
    }
    if parsed.education.is_none() {
        parsed.education = basic.education;
    }
    if parsed.target_titles.is_empty() && !basic.target_titles.is_empty() {
        parsed.target_titles = basic.target_titles.clone();
    }
    if parsed.skills.is_empty() && !basic.skills.is_empty() {
        parsed.skills = basic.skills.clone();
    }
    if parsed
        .summary
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        parsed.summary = basic.summary.clone();
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
