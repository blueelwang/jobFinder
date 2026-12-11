import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

// ---------- AI Gateway ----------

export interface ModelOption {
  id: string;
  name: string;
  badges: string[];
  estimated_cost_hint: string | null;
  recommended: boolean;
}

export type AiProtocol = "openai_compat" | "anthropic" | "gemini";

export interface ProviderInfo {
  id: string;
  name: string;
  description: string;
  group: "domestic" | "foreign" | "custom";
  protocol: AiProtocol;
  base_url: string;
  console_url: string;
  billing_url: string;
  key_prefix: string | null;
  badges: string[];
  needs_overseas_network: boolean;
  requires_base_url: boolean;
  order: number;
  priority: "p0" | "p1";
  tutorial_steps: string[];
  models: ModelOption[];
}

export type ConfigStatus = "untested" | "ok" | "auth_failed" | "insufficient_balance" | "error";

export interface AiConfigRecord {
  id: string;
  provider_id: string;
  display_name: string;
  model_id: string;
  key_masked: string;
  is_default: boolean;
  status: ConfigStatus;
  last_tested_at: number | null;
  custom_base_url: string | null;
  custom_protocol: AiProtocol | null;
  created_at: number;
  updated_at: number;
}

export interface SourceDescriptor {
  id: string;
  name: string;
  login_url: string;
  enabled_in_mvp: boolean;
}

export interface AppInfo {
  name: string;
  version: string;
  providers: ProviderInfo[];
  sources: SourceDescriptor[];
}

export interface ValidateKeyResult {
  hint: string | null;
}

export interface TestResult {
  latency_ms: number;
  model: string;
}

export interface AppErrorDetail {
  provider_id?: string;
  billing_url?: string;
  console_url?: string;
  needs_overseas_network?: boolean;
}

export interface AppErrorPayload {
  code: string;
  message: string;
  detail?: AppErrorDetail;
}

export interface FetchModelsInput {
  provider_id: string;
  api_key?: string;
  config_id?: string;
  custom_base_url?: string;
  custom_protocol?: AiProtocol;
}

export interface TestConnectionInput {
  provider_id: string;
  model_id: string;
  api_key?: string;
  config_id?: string;
  custom_base_url?: string;
  custom_protocol?: AiProtocol;
}

export interface SaveConfigInput {
  id?: string;
  provider_id: string;
  display_name?: string;
  model_id: string;
  api_key?: string;
  set_default?: boolean;
  custom_base_url?: string;
  custom_protocol?: AiProtocol;
  tested_ok?: boolean;
}

// ---------- Profile & Resume ----------

export type Education = "Any" | "College" | "Bachelor" | "Master" | "Doctor";
export type ResumeFormat = "pdf" | "docx" | "markdown" | "plain_text";

export interface WorkExperience {
  company: string;
  title: string;
  period: string;
  highlights: string[];
}

export interface ProjectExperience {
  name: string;
  role: string;
  tech_stack: string[];
  summary: string;
  outcomes: string[];
}

export interface EducationEntry {
  school: string;
  major: string;
  degree: Education;
  period: string;
}

export interface StructuredResume {
  name: string | null;
  summary: string | null;
  years_of_experience: number;
  education: Education | null;
  target_titles: string[];
  skills: string[];
  work_experiences: WorkExperience[];
  projects: ProjectExperience[];
  educations: EducationEntry[];
}

export interface ResumeVersion {
  id: string;
  profile_id: string;
  file_name: string | null;
  format: ResumeFormat;
  raw_text: string;
  structured: StructuredResume;
  redact_pii: boolean;
  created_at: number;
  updated_at: number;
}

export interface UserPreferences {
  keywords: string[];
  tech_categories: string[];
  cities: string[];
  salary_min: number | null;
  salary_max: number | null;
  min_years: number | null;
  education: Education | null;
  company_sizes: string[];
  industries: string[];
  redact_pii: boolean;
}

export interface UserProfile {
  id: string;
  name: string;
  current_resume: ResumeVersion | null;
  preferences: UserPreferences;
  updated_at: number;
}

export interface RedactCounts {
  phones: number;
  emails: number;
  id_cards: number;
  names: number;
}

export interface ImportResumeOutput {
  resume: ResumeVersion;
  ai_parsed: boolean;
  redacted_counts: RedactCounts;
  warning: string | null;
}

// ---------- Jobs & Insight ----------

export type SessionStatus = "LoggedIn" | "LoggedOut";
export type JobMarkKind = "favorite" | "not_interested" | "applied";

export interface SalaryRange {
  min: number;
  max: number;
  months: number;
}

export interface Job {
  source: string;
  source_job_id: string;
  title: string;
  company: string;
  city: string;
  district: string | null;
  salary: SalaryRange | null;
  salary_note?: string | null;
  min_years: number | null;
  education: Education;
  skills: string[];
  description: string;
  url: string;
}

export interface StoredJob {
  id: string;
  job: Job;
  company_size: string | null;
  financing_stage: string | null;
  industry: string | null;
  hr_name: string | null;
  hr_active: string | null;
  benefits: string[];
  dedup_key: string;
  fetched_at: number;
}

export interface MatchBreakdown {
  skills: number;
  keywords: number;
  city: number;
  salary: number;
  experience: number;
  education: number;
}

export interface MatchScore {
  total: number;
  breakdown: MatchBreakdown;
}

export interface JobMark {
  job_id: string;
  kind: JobMarkKind;
  reason: string | null;
  updated_at: number;
}

export type ScoreBasis = "none" | "prefs_only" | "full";

export interface ScoredJob {
  stored: StoredJob;
  score: MatchScore | null;
  score_basis: ScoreBasis;
  matched_skills: string[];
  mark: JobMark | null;
}

export interface JobSearchResponse {
  jobs: ScoredJob[];
  has_more: boolean;
  fetched_count: number;
}

export interface JobListFilter {
  source_id?: string | null;
  keyword?: string | null;
  city?: string | null;
  sort_by?: "score" | "salary" | "latest";
  include_not_interested?: boolean;
  only_favorites?: boolean;
}

export interface ManualJobInput {
  title: string;
  company: string;
  city: string;
  district?: string;
  salary_min?: number;
  salary_max?: number;
  salary_months?: number;
  min_years?: number;
  education?: Education;
  skills: string[];
  description: string;
  url?: string;
  company_size?: string;
  financing_stage?: string;
  industry?: string;
}

export interface SkillGapItem {
  skill: string;
  importance: string;
  jd_evidence: string;
  suggestion: string;
}

export interface MatchedRequirement {
  requirement: string;
  resume_evidence: string;
}

export interface CompanyAttractiveness {
  summary: string;
  highlights: string[];
  risks: string[];
  salary_competitiveness: string;
  disclaimer: string;
}

export interface JobInsightResult {
  overall_score: number;
  verdict: string;
  verdict_summary: string;
  matched_requirements: MatchedRequirement[];
  missing_skills: SkillGapItem[];
  company_attractiveness: CompanyAttractiveness;
  career_outlook: string;
  action_suggestions: string[];
  greeting_draft: string | null;
}

export interface JobInsightResponse {
  record_id: string;
  job_id: string;
  result: JobInsightResult;
  cached: boolean;
  model_id: string;
  created_at: number;
}

// ---------- Resume Review ----------

export interface ResumeDimensionScore {
  dimension: string;
  score: number;
  comment: string;
}

export interface ResumeSuggestion {
  section: string;
  issue: string;
  original: string;
  suggested: string;
  priority: string;
}

export interface ResumeReviewResult {
  overall_score: number;
  target_role: string;
  role_match_score: number;
  summary: string;
  dimensions: ResumeDimensionScore[];
  strengths: string[];
  suggestions: ResumeSuggestion[];
}

export interface ResumeReviewResponse {
  record_id: string;
  result: ResumeReviewResult;
  cached: boolean;
  model_id: string;
  created_at: number;
}

// ---------- Skill Map ----------

export interface SkillTagItem {
  name: string;
  category: string;
  frequency_percent: number;
  required_percent: number;
  aliases: string[];
  source_job_titles: string[];
  user_has: boolean;
}

export interface FilteredRequirement {
  requirement: string;
  reason_type: string;
  explanation: string;
}

export interface SkillMapReport {
  id: string;
  keyword: string;
  city: string | null;
  sample_count: number;
  summary: string;
  tags: SkillTagItem[];
  filtered_out: FilteredRequirement[];
  model_id: string;
  created_at: number;
}

// ---------- Skill Quiz ----------

export type QuestionType = "single_choice" | "multi_choice" | "true_false" | "short_answer";

export interface QuizQuestion {
  id: string;
  skill: string;
  difficulty: string;
  kind: QuestionType;
  prompt: string;
  options: string[];
  correct_answers: string[];
  reference_explanation: string;
}

export interface QuizRecord {
  id: string;
  title: string;
  difficulty: string;
  skills: string[];
  questions: QuizQuestion[];
  model_id: string;
  created_at: number;
}

export interface UserAnswer {
  question_id: string;
  selected: string[];
  text_answer: string | null;
  reported_invalid: boolean;
}

export interface GradedQuestion {
  question_id: string;
  skill: string;
  score: number;
  max_score: number;
  is_correct: boolean;
  excluded_as_invalid: boolean;
  feedback: string;
  reference_answer: string;
}

export interface SkillMastery {
  skill: string;
  mastery_percent: number;
  gap_note: string;
}

export interface ImprovementStep {
  priority: string;
  topic: string;
  learning_path: string;
  resource_types: string[];
  estimated_hours: number;
}

export interface QuizAttemptReport {
  id: string;
  quiz_id: string;
  total_score: number;
  graded_questions: GradedQuestion[];
  skill_mastery: SkillMastery[];
  summary: string;
  improvement_plan: ImprovementStep[];
  created_at: number;
}

// ---------- Runtime helpers ----------

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function normalizeAppError(err: unknown): AppErrorPayload {
  if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
    const obj = err as Record<string, unknown>;
    return {
      code: String(obj.code),
      message: String(obj.message),
      detail:
        typeof obj.detail === "object" && obj.detail !== null
          ? (obj.detail as AppErrorDetail)
          : undefined,
    };
  }
  if (err instanceof Error) {
    return { code: "core.internal", message: err.message };
  }
  return { code: "core.internal", message: String(err) };
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url.startsWith("https://")) {
    throw new Error("仅允许打开 https:// 链接");
  }
  if (isTauriRuntime()) {
    await openUrl(url);
  } else if (typeof window !== "undefined") {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function pickResumeFile(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const selected = await openFileDialog({
    multiple: false,
    directory: false,
    filters: [{ name: "简历文件", extensions: ["pdf", "docx", "md", "markdown", "txt"] }],
  });
  return typeof selected === "string" ? selected : null;
}

// ---------- IPC Calls ----------

export async function fetchAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

export async function aiListProviders(): Promise<ProviderInfo[]> {
  return invoke<ProviderInfo[]>("ai_list_providers");
}

export async function aiListConfigs(): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_list_configs");
}

export async function aiValidateKeyFormat(
  providerId: string,
  apiKey: string,
): Promise<ValidateKeyResult> {
  return invoke<ValidateKeyResult>("ai_validate_key_format", { providerId, apiKey });
}

export async function aiFetchModels(input: FetchModelsInput): Promise<ModelOption[]> {
  return invoke<ModelOption[]>("ai_fetch_models", { input });
}

export async function aiTestConnection(input: TestConnectionInput): Promise<TestResult> {
  return invoke<TestResult>("ai_test_connection", { input });
}

export async function aiSaveConfig(input: SaveConfigInput): Promise<AiConfigRecord> {
  return invoke<AiConfigRecord>("ai_save_config", { input });
}

export async function aiSetDefaultConfig(configId: string): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_set_default_config", { configId });
}

export async function aiDeleteConfig(configId: string): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_delete_config", { configId });
}

// Profile
export async function profileGet(): Promise<UserProfile> {
  return invoke<UserProfile>("profile_get");
}

export async function prefsSet(prefs: UserPreferences): Promise<UserProfile> {
  return invoke<UserProfile>("prefs_set", { prefs });
}

export interface ResumeImportProgress {
  stage: "extracting" | "redacting" | "ai_parsing" | "saving" | "done" | "error";
  percent: number;
  message: string;
}

export async function listenResumeImportProgress(
  handler: (progress: ResumeImportProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<ResumeImportProgress>("resume-import-progress", (event) => {
    handler(event.payload);
  });
}

export async function profileImportResumeFile(input: {
  path: string;
  parse_with_ai?: boolean;
  redact_pii?: boolean;
}): Promise<ImportResumeOutput> {
  return invoke<ImportResumeOutput>("profile_import_resume_file", { input });
}

export async function profileImportResumeText(input: {
  raw_text: string;
  format?: ResumeFormat;
  file_name?: string;
  parse_with_ai?: boolean;
  redact_pii?: boolean;
}): Promise<ImportResumeOutput> {
  return invoke<ImportResumeOutput>("profile_import_resume_text", { input });
}

export async function profileUpdateResume(input: {
  resume_id: string;
  structured: StructuredResume;
  redact_pii?: boolean;
}): Promise<ResumeVersion> {
  return invoke<ResumeVersion>("profile_update_resume", { input });
}

// Jobs & Sources
export async function sourceList(): Promise<SourceDescriptor[]> {
  return invoke<SourceDescriptor[]>("source_list");
}

export async function sourceLogin(sourceId: string): Promise<void> {
  return invoke<void>("source_login", { sourceId });
}

export async function sourceSession(sourceId: string): Promise<SessionStatus> {
  return invoke<SessionStatus>("source_session", { sourceId });
}

export async function jobsSearch(input: {
  source_id: string;
  keyword: string;
  city?: string;
  page?: number;
}): Promise<JobSearchResponse> {
  return invoke<JobSearchResponse>("jobs_search", { input });
}

export async function jobsListCached(filter: JobListFilter = {}): Promise<ScoredJob[]> {
  return invoke<ScoredJob[]>("jobs_list_cached", { filter });
}

export async function jobsImportManual(input: ManualJobInput): Promise<ScoredJob> {
  return invoke<ScoredJob>("jobs_import_manual", { input });
}

export async function jobDetail(jobId: string, refreshRemote = false): Promise<ScoredJob> {
  return invoke<ScoredJob>("job_detail", { jobId, refreshRemote });
}

export async function jobMark(input: {
  job_id: string;
  kind: JobMarkKind | null;
  reason?: string;
}): Promise<JobMark[]> {
  return invoke<JobMark[]>("job_mark", { input });
}

export async function jobOpenInPlatform(jobId: string): Promise<void> {
  return invoke<void>("job_open_in_platform", { jobId });
}

// Resume Review & Job Insight
export interface ResumeReviewProgress {
  stage: "preparing" | "checking_cache" | "calling_ai" | "saving" | "done" | "error";
  percent: number;
  message: string;
}

export async function listenResumeReviewProgress(
  handler: (progress: ResumeReviewProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<ResumeReviewProgress>("resume-review-progress", (event) => {
    handler(event.payload);
  });
}

export async function resumeReview(input: {
  target_role?: string;
  job_id?: string;
  force_refresh?: boolean;
}): Promise<ResumeReviewResponse> {
  return invoke<ResumeReviewResponse>("resume_review", { input });
}

export async function resumeReviewHistory(): Promise<ResumeReviewResponse[]> {
  return invoke<ResumeReviewResponse[]>("resume_review_history");
}

export interface JobAnalyzeProgress {
  job_id: string;
  stage: "preparing" | "checking_cache" | "calling_ai" | "saving" | "done" | "error";
  percent: number;
  message: string;
}

export async function listenJobAnalyzeProgress(
  handler: (progress: JobAnalyzeProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<JobAnalyzeProgress>("job-analyze-progress", (event) => {
    handler(event.payload);
  });
}

export async function jobAnalyze(input: {
  job_id: string;
  force_refresh?: boolean;
}): Promise<JobInsightResponse> {
  return invoke<JobInsightResponse>("job_analyze", { input });
}

export async function jobInsightLatest(jobId: string): Promise<JobInsightResponse | null> {
  return invoke<JobInsightResponse | null>("job_insight_latest", { jobId });
}

// Skill Map
export interface SkillMapProgress {
  stage: "preparing" | "sampling" | "calling_ai" | "saving" | "done" | "error";
  percent: number;
  message: string;
}

export async function listenSkillMapProgress(
  handler: (progress: SkillMapProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<SkillMapProgress>("skill-map-progress", (event) => {
    handler(event.payload);
  });
}

export async function skillMapGenerate(input: {
  keyword: string;
  city?: string;
  extra_jds?: string[];
}): Promise<SkillMapReport> {
  return invoke<SkillMapReport>("skill_map_generate", { input });
}

export async function skillMapList(): Promise<SkillMapReport[]> {
  return invoke<SkillMapReport[]>("skill_map_list");
}

// Skill Quiz
export async function quizGenerate(input: {
  skills?: string[];
  difficulty?: string;
  question_count?: number;
}): Promise<QuizRecord> {
  return invoke<QuizRecord>("quiz_generate", { input });
}

export async function quizList(): Promise<QuizRecord[]> {
  return invoke<QuizRecord[]>("quiz_list");
}

export async function quizSubmit(input: {
  quiz_id: string;
  answers: UserAnswer[];
}): Promise<QuizAttemptReport> {
  return invoke<QuizAttemptReport>("quiz_submit", { input });
}

export async function quizAttempts(quizId?: string): Promise<QuizAttemptReport[]> {
  return invoke<QuizAttemptReport[]>("quiz_attempts", { quizId: quizId ?? null });
}
