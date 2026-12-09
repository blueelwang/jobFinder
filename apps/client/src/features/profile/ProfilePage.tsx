import { useCallback, useEffect, useState } from "react";
import {
  isTauriRuntime,
  listenResumeImportProgress,
  normalizeAppError,
  pickResumeFile,
  prefsSet,
  profileGet,
  profileImportResumeFile,
  profileImportResumeText,
  profileUpdateResume,
  type AppErrorPayload,
  type Education,
  type ImportResumeOutput,
  type ResumeImportProgress,
  type ResumeVersion,
  type StructuredResume,
  type UserPreferences,
  type UserProfile,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

export interface ProfilePageProps {
  onOpenModelSettings?: () => void;
}

const EDUCATION_OPTIONS: { value: Education; label: string }[] = [
  { value: "Any", label: "不限 / 其他（Any）" },
  { value: "College", label: "大专（College）" },
  { value: "Bachelor", label: "本科（Bachelor）" },
  { value: "Master", label: "硕士（Master）" },
  { value: "Doctor", label: "博士（Doctor）" },
];

const FORMAT_LABELS: Record<string, string> = {
  pdf: "PDF",
  docx: "Word (DOCX)",
  markdown: "Markdown",
  plain_text: "纯文本",
};

const IMPORT_STAGE_STEPS: {
  key: "extracting" | "redacting" | "ai_parsing" | "saving";
  label: string;
}[] = [
  { key: "extracting", label: "1. 抽取正文" },
  { key: "redacting", label: "2. 本地脱敏" },
  { key: "ai_parsing", label: "3. AI 解析结构" },
  { key: "saving", label: "4. 本地保存" },
];

function stageIndex(stage: ResumeImportProgress["stage"]): number {
  switch (stage) {
    case "extracting":
      return 0;
    case "redacting":
      return 1;
    case "ai_parsing":
      return 2;
    case "saving":
      return 3;
    case "done":
      return 4;
    default:
      return -1;
  }
}

function parseCommaList(raw: string): string[] {
  return raw
    .split(/[,，、\n]/)
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

function joinList(items: string[]): string {
  return items.join(", ");
}

function parseOptionalInt(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  const n = Number(trimmed);
  if (!Number.isFinite(n) || n < 0) {
    return null;
  }
  return Math.round(n);
}

function formatTimestamp(ts: number): string {
  if (!ts) {
    return "";
  }
  const ms = ts > 1_000_000_000_000 ? ts : ts * 1000;
  try {
    return new Date(ms).toLocaleString("zh-CN");
  } catch {
    return String(ts);
  }
}

export function ProfilePage({ onOpenModelSettings }: ProfilePageProps) {
  const [profile, setProfile] = useState<UserProfile | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  // Resume import controls
  const [pasteText, setPasteText] = useState<string>("");
  const [redactPii, setRedactPii] = useState<boolean>(true);
  const [parseWithAi, setParseWithAi] = useState<boolean>(true);
  const [importing, setImporting] = useState<boolean>(false);
  const [importProgress, setImportProgress] = useState<ResumeImportProgress | null>(null);
  const [importElapsedSec, setImportElapsedSec] = useState<number>(0);
  const [importResult, setImportResult] = useState<ImportResumeOutput | null>(null);
  const [importError, setImportError] = useState<AppErrorPayload | null>(null);
  const [filePickHint, setFilePickHint] = useState<string | null>(null);

  // Editable structured resume state
  const [resume, setResume] = useState<ResumeVersion | null>(null);
  const [yearsOfExperience, setYearsOfExperience] = useState<string>("0");
  const [education, setEducation] = useState<Education>("Any");
  const [targetTitlesText, setTargetTitlesText] = useState<string>("");
  const [skillsText, setSkillsText] = useState<string>("");
  const [summaryText, setSummaryText] = useState<string>("");
  const [savingResume, setSavingResume] = useState<boolean>(false);
  const [resumeSaveMsg, setResumeSaveMsg] = useState<string | null>(null);
  const [resumeSaveErr, setResumeSaveErr] = useState<string | null>(null);

  // Job preferences state
  const [keywordsText, setKeywordsText] = useState<string>("");
  const [citiesText, setCitiesText] = useState<string>("");
  const [salaryMinText, setSalaryMinText] = useState<string>("");
  const [salaryMaxText, setSalaryMaxText] = useState<string>("");
  const [prefRedactPii, setPrefRedactPii] = useState<boolean>(true);
  const [savingPrefs, setSavingPrefs] = useState<boolean>(false);
  const [prefsSaveMsg, setPrefsSaveMsg] = useState<string | null>(null);
  const [prefsSaveErr, setPrefsSaveErr] = useState<string | null>(null);

  const syncResumeForm = useCallback((rv: ResumeVersion | null) => {
    setResume(rv);
    if (!rv) {
      setYearsOfExperience("0");
      setEducation("Any");
      setTargetTitlesText("");
      setSkillsText("");
      setSummaryText("");
      return;
    }
    const s = rv.structured;
    setYearsOfExperience(String(s.years_of_experience ?? 0));
    setEducation(s.education ?? "Any");
    setTargetTitlesText(joinList(s.target_titles ?? []));
    setSkillsText(joinList(s.skills ?? []));
    setSummaryText(s.summary ?? "");
  }, []);

  const syncPrefsForm = useCallback((prefs: UserPreferences) => {
    setKeywordsText(joinList(prefs.keywords ?? []));
    setCitiesText(joinList(prefs.cities ?? []));
    setSalaryMinText(prefs.salary_min != null ? String(prefs.salary_min) : "");
    setSalaryMaxText(prefs.salary_max != null ? String(prefs.salary_max) : "");
    setPrefRedactPii(prefs.redact_pii);
  }, []);

  const loadProfile = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const data = await profileGet();
      setProfile(data);
      syncResumeForm(data.current_resume);
      syncPrefsForm(data.preferences);
      setRedactPii(data.preferences.redact_pii);
    } catch (err) {
      setLoadError(normalizeAppError(err).message);
    } finally {
      setLoading(false);
    }
  }, [syncPrefsForm, syncResumeForm]);

  useEffect(() => {
    void loadProfile();
  }, [loadProfile]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void listenResumeImportProgress((progress) => {
      if (active) {
        setImportProgress(progress);
      }
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      if (unlisten) {
        unlisten();
      }
    };
  }, []);

  useEffect(() => {
    if (!importing) {
      setImportElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      setImportElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [importing]);

  const applyImportOutput = (output: ImportResumeOutput) => {
    setImportResult(output);
    setImportError(null);
    setResumeSaveMsg(null);
    setResumeSaveErr(null);
    syncResumeForm(output.resume);
    setProfile((prev) =>
      prev
        ? {
            ...prev,
            current_resume: output.resume,
            updated_at: output.resume.updated_at,
          }
        : prev,
    );
  };

  const handlePickFile = async () => {
    setFilePickHint(null);
    setImportError(null);
    try {
      const selectedPath = await pickResumeFile();
      if (!selectedPath) {
        if (!isTauriRuntime()) {
          setFilePickHint("当前环境无法打开本地文件对话框，可直接使用下方文本框粘贴简历内容。");
        }
        return;
      }
      setImporting(true);
      setImportResult(null);
      setImportProgress({
        stage: "extracting",
        percent: 10,
        message: "正在读取所选简历文件并抽取正文...",
      });
      const output = await profileImportResumeFile({
        path: selectedPath,
        parse_with_ai: parseWithAi,
        redact_pii: redactPii,
      });
      applyImportOutput(output);
    } catch (err) {
      setImportError(normalizeAppError(err));
    } finally {
      setImporting(false);
      setImportProgress(null);
    }
  };

  const handleImportText = async () => {
    const trimmed = pasteText.trim();
    if (!trimmed) {
      return;
    }
    setImporting(true);
    setImportResult(null);
    setImportError(null);
    setFilePickHint(null);
    setImportProgress({
      stage: "redacting",
      percent: 25,
      message: "正在规范化简历文本并准备解析...",
    });
    try {
      const looksMarkdown = /(^|\n)\s*(#{1,6}\s+|[-*]\s+|\*\*)/.test(trimmed);
      const output = await profileImportResumeText({
        raw_text: trimmed,
        format: looksMarkdown ? "markdown" : "plain_text",
        parse_with_ai: parseWithAi,
        redact_pii: redactPii,
      });
      applyImportOutput(output);
    } catch (err) {
      setImportError(normalizeAppError(err));
    } finally {
      setImporting(false);
      setImportProgress(null);
    }
  };

  const handleReparseCurrentResume = async () => {
    if (!resume || !resume.raw_text.trim()) {
      return;
    }
    setImporting(true);
    setImportResult(null);
    setImportError(null);
    setFilePickHint(null);
    setImportProgress({
      stage: "redacting",
      percent: 25,
      message: "正在使用 AI 重新解析已保存的简历原文...",
    });
    try {
      const output = await profileImportResumeText({
        raw_text: resume.raw_text,
        format: resume.format,
        file_name: resume.file_name ?? undefined,
        parse_with_ai: true,
        redact_pii: redactPii,
      });
      applyImportOutput(output);
    } catch (err) {
      setImportError(normalizeAppError(err));
    } finally {
      setImporting(false);
      setImportProgress(null);
    }
  };

  const handleSaveStructured = async () => {
    if (!resume) {
      return;
    }
    setSavingResume(true);
    setResumeSaveMsg(null);
    setResumeSaveErr(null);
    try {
      const parsedYears = Number(yearsOfExperience);
      const updatedStructured: StructuredResume = {
        ...resume.structured,
        years_of_experience:
          Number.isFinite(parsedYears) && parsedYears >= 0 ? Math.round(parsedYears) : 0,
        education,
        target_titles: parseCommaList(targetTitlesText),
        skills: parseCommaList(skillsText),
        summary: summaryText.trim() ? summaryText.trim() : null,
      };
      const updated = await profileUpdateResume({
        resume_id: resume.id,
        structured: updatedStructured,
        redact_pii: redactPii,
      });
      syncResumeForm(updated);
      setProfile((prev) =>
        prev
          ? {
              ...prev,
              current_resume: updated,
              updated_at: updated.updated_at,
            }
          : prev,
      );
      setResumeSaveMsg("结构化档案已保存");
    } catch (err) {
      setResumeSaveErr(normalizeAppError(err).message);
    } finally {
      setSavingResume(false);
    }
  };

  const handleSavePrefs = async () => {
    setSavingPrefs(true);
    setPrefsSaveMsg(null);
    setPrefsSaveErr(null);
    const salaryMin = parseOptionalInt(salaryMinText);
    const salaryMax = parseOptionalInt(salaryMaxText);
    if (salaryMin !== null && salaryMax !== null && salaryMin > salaryMax) {
      setPrefsSaveErr("最低月薪不能高于最高月薪");
      setSavingPrefs(false);
      return;
    }

    const basePrefs: UserPreferences = profile?.preferences ?? {
      keywords: [],
      tech_categories: [],
      cities: [],
      salary_min: null,
      salary_max: null,
      min_years: null,
      education: null,
      company_sizes: [],
      industries: [],
      redact_pii: true,
    };

    const nextPrefs: UserPreferences = {
      ...basePrefs,
      keywords: parseCommaList(keywordsText),
      cities: parseCommaList(citiesText),
      salary_min: salaryMin,
      salary_max: salaryMax,
      redact_pii: prefRedactPii,
    };

    try {
      const updatedProfile = await prefsSet(nextPrefs);
      setProfile(updatedProfile);
      syncPrefsForm(updatedProfile.preferences);
      setRedactPii(updatedProfile.preferences.redact_pii);
      setPrefsSaveMsg("求职偏好已保存，将用于职位默认筛选与匹配打分");
    } catch (err) {
      setPrefsSaveErr(normalizeAppError(err).message);
    } finally {
      setSavingPrefs(false);
    }
  };

  if (loading) {
    return (
      <section className="card" aria-busy="true">
        正在加载简历档案与求职偏好...
      </section>
    );
  }

  if (loadError) {
    return (
      <section className="card result-card error" role="alert">
        <div>
          <strong>加载个人档案失败</strong>
          <p>{loadError}</p>
        </div>
        <div className="result-actions">
          <button type="button" className="btn btn-secondary" onClick={() => void loadProfile()}>
            重试
          </button>
        </div>
      </section>
    );
  }

  const parsedSkillsPreview = parseCommaList(skillsText);
  const redactedCounts = importResult?.redacted_counts;
  const totalRedacted = redactedCounts
    ? redactedCounts.phones + redactedCounts.emails + redactedCounts.id_cards + redactedCounts.names
    : 0;
  const friendlyImportError =
    importError && (importError.code.startsWith("ai.") || importError.code === "secret.store_error")
      ? toFriendlyAiError(importError)
      : null;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem" }}>
      <header className="page-header" style={{ marginBottom: 0 }}>
        <div>
          <h2>简历档案与求职偏好</h2>
          <p className="muted" style={{ margin: 0 }}>
            所有简历与偏好均保存在本地，发送给 AI 前默认自动脱敏敏感信息。
          </p>
        </div>
        {resume && (
          <div className="badges">
            <span className="badge badge-accent">已导入简历</span>
            <span className="badge">{FORMAT_LABELS[resume.format] ?? resume.format}</span>
          </div>
        )}
      </header>

      {/* 分区 1：简历导入与结构化档案 */}
      <section className="card" aria-labelledby="section-resume-title">
        <div className="page-header" style={{ marginBottom: "0.75rem" }}>
          <div>
            <h3 id="section-resume-title" style={{ margin: "0 0 0.2rem" }}>
              1. 简历导入与结构化档案
            </h3>
            <p className="muted" style={{ margin: 0 }}>
              支持 PDF / Word / Markdown / TXT 文件或直接粘贴纯文本。
            </p>
          </div>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={importing}
            onClick={() => void handlePickFile()}
          >
            {importing ? "正在解析..." : "选择简历文件（PDF / Word / Markdown / TXT）"}
          </button>
        </div>

        {filePickHint && <p className="hint-info">{filePickHint}</p>}

        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "1rem",
            marginTop: "0.75rem",
            padding: "0.75rem",
            borderRadius: "8px",
            background: "var(--surface-subtle)",
            border: "1px solid var(--border)",
          }}
        >
          <label
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: "0.45rem",
              fontSize: "0.88rem",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={redactPii}
              onChange={(e) => setRedactPii(e.target.checked)}
            />
            <span>发送给 AI 前自动脱敏（隐藏手机号、邮箱、证件号、姓名）</span>
          </label>
          <label
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: "0.45rem",
              fontSize: "0.88rem",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={parseWithAi}
              onChange={(e) => setParseWithAi(e.target.checked)}
            />
            <span>使用 AI 自动提取结构化信息</span>
          </label>
        </div>

        <label className="field-label" htmlFor="resume-paste-textarea">
          粘贴简历正文（纯文本 / Markdown）
        </label>
        <textarea
          id="resume-paste-textarea"
          className="text-input"
          rows={6}
          placeholder="直接粘贴简历内容（如工作经历、项目成果、技能栈、教育背景等）..."
          value={pasteText}
          onChange={(e) => setPasteText(e.target.value)}
          style={{ resize: "vertical", fontFamily: "inherit" }}
        />
        <div
          className="input-actions"
          style={{ display: "flex", alignItems: "center", gap: "0.75rem", flexWrap: "wrap" }}
        >
          <button
            type="button"
            className="btn btn-primary"
            disabled={importing || pasteText.trim().length === 0}
            onClick={() => void handleImportText()}
          >
            {importing ? "正在导入并解析..." : "导入并解析简历"}
          </button>
          {pasteText.length > 0 && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              disabled={importing}
              onClick={() => setPasteText("")}
            >
              清空输入
            </button>
          )}
        </div>

        {importing && importProgress && (
          <div
            className="card"
            role="status"
            aria-live="polite"
            style={{
              marginTop: "0.9rem",
              padding: "0.9rem 1rem",
              background: "var(--surface-subtle)",
              borderColor: "var(--accent)",
            }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                gap: "0.75rem",
                marginBottom: "0.5rem",
              }}
            >
              <strong style={{ fontSize: "0.92rem" }}>{importProgress.message}</strong>
              <span className="muted" style={{ fontSize: "0.84rem", whiteSpace: "nowrap" }}>
                {importProgress.percent}% · 已用 {importElapsedSec} 秒
              </span>
            </div>
            <div
              role="progressbar"
              aria-label="简历解析进度"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={importProgress.percent}
              style={{
                height: "8px",
                borderRadius: "999px",
                background: "var(--border)",
                overflow: "hidden",
              }}
            >
              <div
                style={{
                  height: "100%",
                  width: `${Math.min(100, Math.max(5, importProgress.percent))}%`,
                  background: "var(--accent)",
                  transition: "width 240ms ease",
                }}
              />
            </div>
            <div className="badges" style={{ marginTop: "0.6rem" }}>
              {IMPORT_STAGE_STEPS.map((step, idx) => {
                const currentIdx = stageIndex(importProgress.stage);
                const skipped = step.key === "ai_parsing" && !parseWithAi;
                const isDone = !skipped && currentIdx > idx;
                const isActive = !skipped && currentIdx === idx;
                return (
                  <span
                    key={step.key}
                    className={`badge ${isDone ? "status-ok" : isActive ? "badge-accent" : ""}`}
                  >
                    {isDone ? "✓ " : isActive ? "● " : ""}
                    {step.label}
                    {skipped ? "（已跳过）" : ""}
                  </span>
                );
              })}
            </div>
          </div>
        )}

        {importResult && (
          <div className="result-card success" role="status">
            <div>
              <strong>简历导入成功</strong>
              <div className="badges" style={{ marginTop: "0.35rem" }}>
                <span className="badge badge-accent">
                  {importResult.ai_parsed ? "AI 已结构化提取" : "本地基础提取"}
                </span>
                {redactedCounts && (
                  <span className="badge status-ok">
                    {totalRedacted > 0
                      ? `已脱敏 ${totalRedacted} 处（手机号 ${redactedCounts.phones}、邮箱 ${redactedCounts.emails}、证件号 ${redactedCounts.id_cards}、姓名 ${redactedCounts.names}）`
                      : "已检查敏感信息（手机号 0、邮箱 0、证件号 0、姓名 0）"}
                  </span>
                )}
              </div>
            </div>
          </div>
        )}

        {importResult?.warning && (
          <div className="hint-warn" role="status">
            <span>提示：{importResult.warning}</span>
            <div style={{ display: "inline-flex", gap: "0.5rem", flexWrap: "wrap" }}>
              {resume && !importResult.ai_parsed && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={importing}
                  onClick={() => void handleReparseCurrentResume()}
                >
                  用 AI 重新解析
                </button>
              )}
              {onOpenModelSettings && (
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={onOpenModelSettings}
                >
                  配置 AI 模型
                </button>
              )}
            </div>
          </div>
        )}

        {importError && (
          <div className="result-card error" role="alert">
            <div>
              <strong>
                {importError.code === "ai.not_configured"
                  ? "尚未配置 AI 模型"
                  : (friendlyImportError?.title ?? "简历导入失败")}
              </strong>
              <p>
                {importError.code === "ai.not_configured"
                  ? "请先配置 AI 模型，或取消勾选「使用 AI 自动提取结构化信息」后再导入。"
                  : (friendlyImportError?.suggestion ?? importError.message)}
              </p>
            </div>
            {onOpenModelSettings &&
              (importError.code === "ai.not_configured" || importError.code.startsWith("ai.")) && (
                <div className="result-actions">
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    onClick={onOpenModelSettings}
                  >
                    前往模型配置
                  </button>
                </div>
              )}
          </div>
        )}

        {resume && (
          <div
            style={{
              marginTop: "1.25rem",
              paddingTop: "1.25rem",
              borderTop: "1px solid var(--border)",
            }}
          >
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: "0.75rem",
                flexWrap: "wrap",
                marginBottom: "0.5rem",
              }}
            >
              <h4 style={{ margin: 0 }}>结构化简历档案（可手动校正）</h4>
              <div className="badges" style={{ alignItems: "center" }}>
                {resume.file_name && <span className="badge">{resume.file_name}</span>}
                {resume.redact_pii && <span className="badge status-ok">已启用脱敏</span>}
                {resume.updated_at > 0 && (
                  <span className="badge">更新于 {formatTimestamp(resume.updated_at)}</span>
                )}
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={importing}
                  onClick={() => void handleReparseCurrentResume()}
                >
                  {importing ? "正在解析..." : "用 AI 重新解析"}
                </button>
              </div>
            </div>

            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                gap: "0.85rem",
              }}
            >
              <div>
                <label className="field-label" htmlFor="resume-years">
                  工作年限（年）
                </label>
                <input
                  id="resume-years"
                  type="number"
                  min={0}
                  max={50}
                  className="text-input"
                  value={yearsOfExperience}
                  onChange={(e) => setYearsOfExperience(e.target.value)}
                />
              </div>
              <div>
                <label className="field-label" htmlFor="resume-education">
                  最高学历
                </label>
                <select
                  id="resume-education"
                  className="text-input"
                  value={education}
                  onChange={(e) => setEducation(e.target.value as Education)}
                >
                  {EDUCATION_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            <label className="field-label" htmlFor="resume-target-titles">
              目标职位（逗号分隔）
            </label>
            <input
              id="resume-target-titles"
              type="text"
              className="text-input"
              placeholder="例如：高级前端工程师, 全栈工程师"
              value={targetTitlesText}
              onChange={(e) => setTargetTitlesText(e.target.value)}
            />

            <label className="field-label" htmlFor="resume-skills">
              核心技能标签（逗号分隔）
            </label>
            <input
              id="resume-skills"
              type="text"
              className="text-input"
              placeholder="例如：TypeScript, React, Rust, PostgreSQL"
              value={skillsText}
              onChange={(e) => setSkillsText(e.target.value)}
            />
            {parsedSkillsPreview.length > 0 && (
              <div className="badges" style={{ marginTop: "0.45rem" }}>
                {parsedSkillsPreview.map((skill) => (
                  <span key={skill} className="badge badge-accent">
                    {skill}
                  </span>
                ))}
              </div>
            )}

            <label className="field-label" htmlFor="resume-summary">
              个人简介
            </label>
            <textarea
              id="resume-summary"
              className="text-input"
              rows={3}
              placeholder="简述核心优势、代表性项目成果与技术特长..."
              value={summaryText}
              onChange={(e) => setSummaryText(e.target.value)}
              style={{ resize: "vertical", fontFamily: "inherit" }}
            />

            <div
              style={{
                marginTop: "0.85rem",
                display: "flex",
                alignItems: "center",
                gap: "0.75rem",
                flexWrap: "wrap",
              }}
            >
              <button
                type="button"
                className="btn btn-primary"
                disabled={savingResume}
                onClick={() => void handleSaveStructured()}
              >
                {savingResume ? "正在保存..." : "保存修改"}
              </button>
              {resumeSaveMsg && (
                <span className="inline-ok" role="status">
                  {resumeSaveMsg}
                </span>
              )}
              {resumeSaveErr && (
                <span className="inline-err" role="alert">
                  {resumeSaveErr}
                </span>
              )}
            </div>

            {resume.raw_text.trim().length > 0 && (
              <details
                style={{
                  marginTop: "1rem",
                  padding: "0.75rem 0.9rem",
                  borderRadius: "8px",
                  border: "1px solid var(--border)",
                  background: "var(--surface-subtle)",
                }}
              >
                <summary
                  style={{
                    cursor: "pointer",
                    fontSize: "0.88rem",
                    fontWeight: 600,
                    color: "var(--text)",
                  }}
                >
                  查看已抽取的简历原文（共 {resume.raw_text.length} 字）
                </summary>
                <pre
                  style={{
                    margin: "0.65rem 0 0",
                    maxHeight: "260px",
                    overflow: "auto",
                    whiteSpace: "pre-wrap",
                    wordBreak: "break-word",
                    fontSize: "0.84rem",
                    lineHeight: 1.55,
                    fontFamily: "inherit",
                    color: "var(--text-secondary)",
                  }}
                >
                  {resume.raw_text}
                </pre>
              </details>
            )}
          </div>
        )}
      </section>

      {/* 分区 2：求职偏好设置 */}
      <section className="card" aria-labelledby="section-prefs-title">
        <h3 id="section-prefs-title" style={{ margin: "0 0 0.25rem" }}>
          2. 求职偏好设置
        </h3>
        <p className="muted" style={{ margin: "0 0 0.75rem" }}>
          用于职位列表默认筛选与岗位规则匹配打分。
        </p>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))",
            gap: "0.85rem",
          }}
        >
          <div>
            <label className="field-label" htmlFor="prefs-keywords">
              期望关键词（逗号分隔）
            </label>
            <input
              id="prefs-keywords"
              type="text"
              className="text-input"
              placeholder="例如：React, Rust, 前端架构"
              value={keywordsText}
              onChange={(e) => setKeywordsText(e.target.value)}
            />
          </div>
          <div>
            <label className="field-label" htmlFor="prefs-cities">
              期望城市（逗号分隔）
            </label>
            <input
              id="prefs-cities"
              type="text"
              className="text-input"
              placeholder="例如：上海, 杭州, 远程"
              value={citiesText}
              onChange={(e) => setCitiesText(e.target.value)}
            />
          </div>
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
            gap: "0.85rem",
          }}
        >
          <div>
            <label className="field-label" htmlFor="prefs-salary-min">
              最低期望月薪（元）
            </label>
            <input
              id="prefs-salary-min"
              type="number"
              min={0}
              step={1000}
              className="text-input"
              placeholder="例如：25000"
              value={salaryMinText}
              onChange={(e) => setSalaryMinText(e.target.value)}
            />
          </div>
          <div>
            <label className="field-label" htmlFor="prefs-salary-max">
              最高期望月薪（元）
            </label>
            <input
              id="prefs-salary-max"
              type="number"
              min={0}
              step={1000}
              className="text-input"
              placeholder="例如：40000"
              value={salaryMaxText}
              onChange={(e) => setSalaryMaxText(e.target.value)}
            />
          </div>
        </div>

        <label
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: "0.45rem",
            marginTop: "0.9rem",
            fontSize: "0.9rem",
            cursor: "pointer",
          }}
        >
          <input
            type="checkbox"
            checked={prefRedactPii}
            onChange={(e) => setPrefRedactPii(e.target.checked)}
          />
          <span>敏感信息默认脱敏（向 AI 发送简历或分析请求时默认隐藏隐私字段）</span>
        </label>

        <div
          style={{
            marginTop: "1rem",
            display: "flex",
            alignItems: "center",
            gap: "0.75rem",
            flexWrap: "wrap",
          }}
        >
          <button
            type="button"
            className="btn btn-primary"
            disabled={savingPrefs}
            onClick={() => void handleSavePrefs()}
          >
            {savingPrefs ? "正在保存..." : "保存求职偏好"}
          </button>
          {prefsSaveMsg && (
            <span className="inline-ok" role="status">
              {prefsSaveMsg}
            </span>
          )}
          {prefsSaveErr && (
            <span className="inline-err" role="alert">
              {prefsSaveErr}
            </span>
          )}
        </div>
      </section>
    </div>
  );
}
