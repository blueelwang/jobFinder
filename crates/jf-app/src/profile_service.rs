//! 简历导入、脱敏、AI 结构化解析与求职偏好服务（PRD 4.0）。

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use jf_ai::prompts::{RESUME_PARSE_SYSTEM, RESUME_PARSE_VERSION};
use jf_ai::{ChatMessage, ChatRequest, chat_json};
use jf_core::profile::{
    ProfileRepository, ResumeFormat, ResumeVersion, StructuredResume, UserPreferences, UserProfile,
};
use jf_resume::{RedactCounts, extract_from_path, normalize_plain_text, redact_pii};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ai_service::AiService;
use crate::error::AppErrorPayload;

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
        let path = Path::new(&input.path);
        let (format, raw_text) = extract_from_path(path)
            .map_err(|e| AppErrorPayload::new("resume.extract_failed", e.to_string()))?;
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(ToOwned::to_owned);

        self.import_resume_text(ImportResumeTextInput {
            raw_text,
            format: Some(format),
            file_name,
            parse_with_ai: input.parse_with_ai,
            redact_pii: input.redact_pii,
        })
        .await
    }

    pub async fn import_resume_text(
        &self,
        input: ImportResumeTextInput,
    ) -> Result<ImportResumeOutput, AppErrorPayload> {
        let normalized = normalize_plain_text(&input.raw_text);
        if normalized.is_empty() {
            return Err(AppErrorPayload::new(
                "core.invalid_input",
                "简历内容不能为空",
            ));
        }

        let profile = self.repo.get_default()?;
        let should_redact = input.redact_pii.unwrap_or(profile.preferences.redact_pii);
        let redact_report = if should_redact {
            redact_pii(&normalized, None)
        } else {
            jf_resume::RedactReport {
                redacted_text: normalized.clone(),
                counts: RedactCounts::default(),
            }
        };

        let mut structured = StructuredResume::default();
        let mut ai_parsed = false;
        let mut warning = None;

        if input.parse_with_ai {
            match self.ai.resolve_default_provider() {
                Ok((provider, model_id, provider_info)) => {
                    let req = ChatRequest {
                        model: model_id,
                        messages: vec![
                            ChatMessage::system(RESUME_PARSE_SYSTEM),
                            ChatMessage::user(format!(
                                "提示词版本：{RESUME_PARSE_VERSION}\n\n请解析以下简历正文：\n\n{}",
                                redact_report.redacted_text
                            )),
                        ],
                        max_tokens: Some(2048),
                        temperature: Some(0.1),
                        json_mode: true,
                    };
                    match chat_json::<StructuredResume>(provider.as_ref(), req).await {
                        Ok((parsed, _)) => {
                            structured = parsed;
                            ai_parsed = true;
                        }
                        Err(e) => {
                            let payload = AppErrorPayload::from_ai(&e, Some(&provider_info));
                            warning = Some(format!(
                                "简历原文已保存，但 AI 结构化解析未成功（{}），你仍可手动补充字段",
                                payload.code
                            ));
                        }
                    }
                }
                Err(_) => {
                    warning = Some("尚未配置 AI 模型，已保存简历原文，配置模型后可一键解析".into());
                }
            }
        }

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

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
