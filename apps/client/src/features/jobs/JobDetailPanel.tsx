import { useCallback, useEffect, useState } from "react";
import {
  jobAnalyze,
  jobDetail,
  jobInsightLatest,
  jobOpenInPlatform,
  listenJobAnalyzeProgress,
  normalizeAppError,
  openExternalUrl,
  sourceLogin,
  type AppErrorPayload,
  type Education,
  type JobAnalyzeProgress,
  type JobInsightResponse,
  type JobMarkKind,
  type SalaryRange,
  type ScoredJob,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

export function formatSalary(salary: SalaryRange | null, salaryNote?: string | null): string {
  if (!salary) {
    return salaryNote?.trim() || "薪资面议";
  }
  const formatPart = (val: number) => {
    if (val >= 1000) {
      const k = val / 1000;
      return Number.isInteger(k) ? String(k) : k.toFixed(1);
    }
    return String(val);
  };
  const unit = salary.min >= 1000 || salary.max >= 1000 ? "K" : "元";
  const rangeText =
    salary.min === salary.max
      ? `${formatPart(salary.min)}${unit}`
      : `${formatPart(salary.min)}-${formatPart(salary.max)}${unit}`;
  return salary.months > 12 ? `${rangeText}·${salary.months}薪` : rangeText;
}

export function formatEducation(edu: Education): string {
  switch (edu) {
    case "College":
      return "大专及以上";
    case "Bachelor":
      return "本科及以上";
    case "Master":
      return "硕士及以上";
    case "Doctor":
      return "博士";
    default:
      return "学历不限";
  }
}

export function formatSourceName(source: string): string {
  switch (source) {
    case "boss":
      return "BOSS 直聘";
    case "chinahr":
      return "中华英才网";
    case "manual":
      return "手动导入";
    default:
      return source;
  }
}

export function formatExperience(minYears: number | null): string {
  if (minYears === null || minYears <= 0) {
    return "经验不限";
  }
  return `${minYears}年以上`;
}

function getVerdictMeta(verdict: string): { label: string; className: string } {
  const normalized = verdict.trim().toLowerCase();
  if (normalized === "strongly_recommend" || verdict === "强烈推荐") {
    return { label: "强烈推荐", className: "status-ok" };
  }
  if (normalized === "worth_trying" || verdict === "可以尝试") {
    return { label: "可以尝试", className: "badge-accent" };
  }
  if (normalized === "not_recommended" || verdict === "不建议") {
    return { label: "不建议", className: "status-error" };
  }
  return { label: verdict || "评估完成", className: "status-muted" };
}

function isHardImportance(importance: string): boolean {
  const normalized = importance.trim().toLowerCase();
  return normalized === "hard" || normalized === "required" || importance.includes("硬性");
}

function scoreBadgeClass(score: number): string {
  if (score >= 75) return "status-ok";
  if (score >= 50) return "badge-accent";
  return "status-muted";
}

const ANALYZE_STAGE_STEPS: {
  key: "preparing" | "checking_cache" | "calling_ai" | "saving";
  label: string;
}[] = [
  { key: "preparing", label: "1. 准备简历与 JD" },
  { key: "checking_cache", label: "2. 检查缓存" },
  { key: "calling_ai", label: "3. AI 深度推理" },
  { key: "saving", label: "4. 生成报告" },
];

function analyzeStageIndex(stage: JobAnalyzeProgress["stage"]): number {
  switch (stage) {
    case "preparing":
      return 0;
    case "checking_cache":
      return 1;
    case "calling_ai":
      return 2;
    case "saving":
      return 3;
    case "done":
      return 4;
    default:
      return -1;
  }
}

function getAiWaitSubHint(elapsedSec: number): string {
  if (elapsedSec < 6) {
    return "正在逐条对照你的简历经历与岗位核心要求...";
  }
  if (elapsedSec < 15) {
    return "正在评估欠缺能力、公司吸引力与岗位成长前景...";
  }
  if (elapsedSec < 30) {
    return "正在生成个性化沟通打招呼话术与结构化报告...";
  }
  return "模型仍在深度思考中（长简历或推理模型耗时稍长，请稍候，超时会自动提示）...";
}

export interface JobDetailPanelProps {
  scoredJob: ScoredJob;
  onClose: () => void;
  onJobUpdated?: (updated: ScoredJob) => void;
  onMarkChange?: (jobId: string, kind: JobMarkKind | null) => Promise<void> | void;
  onOpenModelSettings?: () => void;
  onGoProfile?: () => void;
}

export function JobDetailPanel({
  scoredJob,
  onClose,
  onJobUpdated,
  onMarkChange,
  onOpenModelSettings,
  onGoProfile,
}: JobDetailPanelProps) {
  const { stored, score, score_basis: scoreBasis, matched_skills: matchedSkills, mark } = scoredJob;
  const { job } = stored;

  const [insight, setInsight] = useState<JobInsightResponse | null>(null);
  const [loadingCached, setLoadingCached] = useState(false);
  const [analyzing, setAnalyzing] = useState(false);
  const [analyzeProgress, setAnalyzeProgress] = useState<JobAnalyzeProgress | null>(null);
  const [analyzeElapsedSec, setAnalyzeElapsedSec] = useState(0);
  const [refreshingDetail, setRefreshingDetail] = useState(false);
  const [detailError, setDetailError] = useState<AppErrorPayload | null>(null);
  const [error, setError] = useState<AppErrorPayload | null>(null);
  const [openUrlError, setOpenUrlError] = useState<string | null>(null);
  const [copiedGreeting, setCopiedGreeting] = useState(false);

  const matchedSet = new Set(matchedSkills.map((s) => s.trim().toLowerCase()));
  const hasExternalUrl = job.url.startsWith("https://");

  useEffect(() => {
    let cancelled = false;
    setInsight(null);
    setError(null);
    setDetailError(null);
    setOpenUrlError(null);
    setCopiedGreeting(false);
    setLoadingCached(true);

    jobInsightLatest(stored.id)
      .then((cached) => {
        if (!cancelled) {
          setInsight(cached);
        }
      })
      .catch(() => {
        // 缓存读取失败不阻断详情展示
      })
      .finally(() => {
        if (!cancelled) {
          setLoadingCached(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [stored.id]);

  // 列表页通常不含完整 JD：打开详情时若本地尚未缓存 JD 正文，自动从原站拉取一次
  useEffect(() => {
    if (job.source === "manual" || job.description.trim().length > 0) {
      return;
    }
    let cancelled = false;
    setRefreshingDetail(true);
    setDetailError(null);
    jobDetail(stored.id, true)
      .then((updated) => {
        if (!cancelled) {
          onJobUpdated?.(updated);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setDetailError(normalizeAppError(err));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setRefreshingDetail(false);
        }
      });

    return () => {
      cancelled = true;
    };
    // 仅在切换职位且描述为空时触发一次自动拉取
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stored.id]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void listenJobAnalyzeProgress((progress) => {
      if (active && progress.job_id === stored.id) {
        setAnalyzeProgress(progress);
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
  }, [stored.id]);

  useEffect(() => {
    if (!analyzing) {
      setAnalyzeElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      setAnalyzeElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [analyzing]);

  const handleAnalyze = useCallback(
    async (forceRefresh: boolean) => {
      setAnalyzing(true);
      setError(null);
      setAnalyzeProgress({
        job_id: stored.id,
        stage: "preparing",
        percent: 12,
        message: "正在准备简历与本岗位 JD，准备启动 AI 深度分析...",
      });
      try {
        const res = await jobAnalyze({
          job_id: stored.id,
          force_refresh: forceRefresh,
        });
        setInsight(res);
      } catch (err) {
        setError(normalizeAppError(err));
      } finally {
        setAnalyzing(false);
        setAnalyzeProgress(null);
      }
    },
    [stored.id],
  );

  const handleRefreshRemote = async () => {
    setRefreshingDetail(true);
    setDetailError(null);
    try {
      const updated = await jobDetail(stored.id, true);
      onJobUpdated?.(updated);
    } catch (err) {
      setDetailError(normalizeAppError(err));
    } finally {
      setRefreshingDetail(false);
    }
  };

  const handleOpenInPlatform = async () => {
    setOpenUrlError(null);
    try {
      await jobOpenInPlatform(stored.id);
    } catch (err) {
      setOpenUrlError(normalizeAppError(err).message);
    }
  };

  const handleOpenExternal = async () => {
    setOpenUrlError(null);
    try {
      await openExternalUrl(job.url);
    } catch (err) {
      setOpenUrlError(normalizeAppError(err).message);
    }
  };

  const handleCopyGreeting = async (text: string) => {
    try {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        await navigator.clipboard.writeText(text);
      }
      setCopiedGreeting(true);
      setTimeout(() => setCopiedGreeting(false), 2500);
    } catch {
      setCopiedGreeting(false);
    }
  };

  const toggleMark = (target: JobMarkKind) => {
    if (!onMarkChange) return;
    const nextKind = mark?.kind === target ? null : target;
    void onMarkChange(stored.id, nextKind);
  };

  const friendlyAiErr =
    error &&
    ((error.code.startsWith("ai.") && error.code !== "ai.not_configured") ||
      error.code === "secret.store_error")
      ? toFriendlyAiError(error)
      : null;

  const displayedAnalyzePercent = analyzeProgress
    ? analyzeProgress.stage === "calling_ai"
      ? Math.min(88, Math.max(analyzeProgress.percent, 50 + Math.floor(analyzeElapsedSec * 1.4)))
      : analyzeProgress.percent
    : 0;

  const companyMetaParts = [stored.company_size, stored.financing_stage, stored.industry].filter(
    (v): v is string => Boolean(v && v.trim()),
  );
  const uniqueSkills = Array.from(new Set(job.skills.map((s) => s.trim()).filter(Boolean)));
  const uniqueBenefits = Array.from(new Set(stored.benefits.map((b) => b.trim()).filter(Boolean)));
  const hrDisplayText = (() => {
    const name = stored.hr_name?.trim() || "";
    const active = stored.hr_active?.trim() || "";
    if (!name && !active) return "";
    if (!name) return `招聘负责人（${active}）`;
    if (!active || name.includes(active)) return name;
    return `${name}（${active}）`;
  })();

  return (
    <section className="job-detail-panel" aria-label="职位详情与 AI 分析">
      <div className="page-header" style={{ alignItems: "center", marginBottom: "1rem" }}>
        <button type="button" className="btn btn-ghost btn-sm" onClick={onClose}>
          ← 返回职位列表
        </button>
        <div className="config-actions">
          {job.source !== "manual" && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={refreshingDetail}
              onClick={handleRefreshRemote}
            >
              {refreshingDetail ? "刷新中..." : "刷新原站详情"}
            </button>
          )}
          {onMarkChange && (
            <>
              <button
                type="button"
                className={`btn btn-sm ${mark?.kind === "favorite" ? "btn-primary" : "btn-secondary"}`}
                onClick={() => toggleMark("favorite")}
              >
                {mark?.kind === "favorite" ? "★ 已收藏" : "☆ 收藏"}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${mark?.kind === "applied" ? "btn-primary" : "btn-secondary"}`}
                onClick={() => toggleMark("applied")}
              >
                {mark?.kind === "applied" ? "✓ 已投递" : "标记已投递"}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${mark?.kind === "not_interested" ? "btn-danger" : "btn-ghost"}`}
                onClick={() => toggleMark("not_interested")}
              >
                {mark?.kind === "not_interested" ? "已标不感兴趣" : "不感兴趣"}
              </button>
            </>
          )}
        </div>
      </div>

      {/* 职位基础信息卡片 */}
      <div className="card" style={{ marginBottom: "1rem" }}>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "flex-start",
            gap: "1rem",
            flexWrap: "wrap",
          }}
        >
          <div>
            <div className="config-title-row">
              <h2 style={{ margin: 0, fontSize: "1.35rem" }}>{job.title}</h2>
              <span className="badge">{formatSourceName(job.source)}</span>
              {score ? (
                <span className={`badge ${scoreBadgeClass(score.total)}`}>
                  {scoreBasis === "prefs_only" ? "偏好匹配" : "规则匹配"} {score.total} 分
                </span>
              ) : (
                <span className="badge status-muted">未上传简历，暂未计算匹配分</span>
              )}
            </div>
            <p style={{ margin: "0.35rem 0 0", fontWeight: 600 }}>
              {job.company}
              {companyMetaParts.length > 0 && (
                <span className="muted" style={{ fontWeight: 400, marginLeft: "0.5rem" }}>
                  · {companyMetaParts.join(" · ")}
                </span>
              )}
            </p>
          </div>
          <div style={{ textAlign: "right" }}>
            <div
              style={{ fontSize: "1.2rem", fontWeight: 700, color: "var(--accent)" }}
              title={
                !job.salary && job.salary_note?.includes("加密")
                  ? "BOSS 直聘对列表页薪资做了字体加密保护，点击「去原平台沟通 / 投递」可直接查看明文薪资"
                  : undefined
              }
            >
              {formatSalary(job.salary, job.salary_note)}
            </div>
            <div className="muted" style={{ fontSize: "0.85rem" }}>
              {job.city}
              {job.district ? ` · ${job.district}` : ""} · {formatExperience(job.min_years)} ·{" "}
              {formatEducation(job.education)}
            </div>
          </div>
        </div>

        {hrDisplayText && (
          <div className="config-meta" style={{ marginTop: "0.75rem" }}>
            <span>HR 信息：{hrDisplayText}</span>
          </div>
        )}

        {uniqueSkills.length > 0 && (
          <div style={{ marginTop: "0.85rem" }}>
            <div className="muted" style={{ fontSize: "0.82rem", marginBottom: "0.35rem" }}>
              技能要求（蓝色为简历已命中）：
            </div>
            <div className="badges">
              {uniqueSkills.map((skill) => {
                const hit = matchedSet.has(skill.trim().toLowerCase());
                return (
                  <span
                    key={skill}
                    className={`badge ${hit ? "badge-accent" : ""}`}
                    data-matched={hit ? "true" : "false"}
                  >
                    {hit ? `✓ ${skill}` : skill}
                  </span>
                );
              })}
            </div>
          </div>
        )}

        {uniqueBenefits.length > 0 && (
          <div style={{ marginTop: "0.75rem" }}>
            <div className="muted" style={{ fontSize: "0.82rem", marginBottom: "0.35rem" }}>
              福利标签：
            </div>
            <div className="badges">
              {uniqueBenefits.map((b) => (
                <span key={b} className="badge status-ok">
                  {b}
                </span>
              ))}
            </div>
          </div>
        )}

        {/* 去原平台沟通 / 投递 */}
        <div
          style={{
            marginTop: "1rem",
            paddingTop: "0.9rem",
            borderTop: "1px solid var(--border)",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            flexWrap: "wrap",
            gap: "0.75rem",
          }}
        >
          <span className="muted" style={{ fontSize: "0.83rem" }}>
            合规说明：将在 JobFinder 内置浏览器（保留已登录状态）中打开原职位页，移动端自动唤起原平台
            App；所有沟通与投递均由你本人操作。
          </span>
          <div style={{ display: "inline-flex", gap: "0.5rem", flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn btn-primary"
              disabled={!hasExternalUrl}
              title={
                hasExternalUrl
                  ? `在 JobFinder 内置浏览器（或移动端原平台 App）中打开：${job.url}`
                  : "该手动导入职位未附带原平台链接"
              }
              onClick={handleOpenInPlatform}
            >
              去原平台沟通 / 投递
            </button>
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              disabled={!hasExternalUrl}
              title={hasExternalUrl ? `在系统默认浏览器中打开：${job.url}` : "未附带原平台链接"}
              onClick={handleOpenExternal}
            >
              系统浏览器打开 ↗
            </button>
          </div>
        </div>
        {openUrlError && (
          <p className="inline-err" role="alert" style={{ marginTop: "0.5rem" }}>
            ❌ 打开外部链接失败：{openUrlError}
          </p>
        )}
      </div>

      {/* AI 匹配度分析卡片 */}
      <div className="card" style={{ marginBottom: "1rem" }}>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            flexWrap: "wrap",
            gap: "0.75rem",
            marginBottom: "0.75rem",
          }}
        >
          <div>
            <h3 style={{ margin: 0 }}>AI 匹配度深度分析</h3>
            <p className="muted" style={{ margin: "0.2rem 0 0", fontSize: "0.85rem" }}>
              对照你的简历与本岗位 JD，逐条拆解已满足要求、欠缺能力、公司吸引力与沟通话术
            </p>
          </div>
          <div className="config-actions">
            {insight ? (
              <button
                type="button"
                className="btn btn-secondary"
                disabled={analyzing}
                onClick={() => void handleAnalyze(true)}
              >
                {analyzing ? "重新分析中..." : "重新分析"}
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-primary"
                disabled={analyzing}
                onClick={() => void handleAnalyze(false)}
              >
                {analyzing ? "AI 分析中..." : "✨ AI 匹配度分析"}
              </button>
            )}
          </div>
        </div>

        {loadingCached && !insight && !analyzing && (
          <p className="muted">正在检查是否已有缓存的分析结果...</p>
        )}

        {analyzing && analyzeProgress && (
          <div
            className="card"
            role="status"
            aria-live="polite"
            style={{
              marginTop: "0.5rem",
              marginBottom: "0.75rem",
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
                marginBottom: "0.45rem",
              }}
            >
              <strong style={{ fontSize: "0.92rem" }}>{analyzeProgress.message}</strong>
              <span className="muted" style={{ fontSize: "0.84rem", whiteSpace: "nowrap" }}>
                {displayedAnalyzePercent}% · 已用 {analyzeElapsedSec} 秒
              </span>
            </div>
            <div
              role="progressbar"
              aria-label="AI 匹配度分析进度"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={displayedAnalyzePercent}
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
                  width: `${Math.min(100, Math.max(5, displayedAnalyzePercent))}%`,
                  background: "var(--accent)",
                  transition: "width 300ms ease",
                }}
              />
            </div>
            {analyzeProgress.stage === "calling_ai" && (
              <p className="muted" style={{ margin: "0.5rem 0 0", fontSize: "0.84rem" }}>
                {getAiWaitSubHint(analyzeElapsedSec)}
              </p>
            )}
            <div className="badges" style={{ marginTop: "0.6rem" }}>
              {ANALYZE_STAGE_STEPS.map((step, idx) => {
                const currentIdx = analyzeStageIndex(analyzeProgress.stage);
                const isDone = currentIdx > idx;
                const isActive = currentIdx === idx;
                return (
                  <span
                    key={step.key}
                    className={`badge ${isDone ? "status-ok" : isActive ? "badge-accent" : ""}`}
                  >
                    {isDone ? "✓ " : isActive ? "● " : ""}
                    {step.label}
                  </span>
                );
              })}
            </div>
          </div>
        )}

        {error && (
          <div className="result-card error" role="alert" style={{ marginTop: "0.5rem" }}>
            <div>
              <strong>
                {error.code === "profile.no_resume"
                  ? "请先导入简历"
                  : error.code === "ai.not_configured"
                    ? "尚未配置 AI 模型"
                    : friendlyAiErr
                      ? friendlyAiErr.title
                      : "分析失败"}
              </strong>
              <p>{friendlyAiErr ? friendlyAiErr.suggestion : error.message}</p>
            </div>
            <div className="result-actions">
              {error.code === "profile.no_resume" && onGoProfile && (
                <button type="button" className="btn btn-primary btn-sm" onClick={onGoProfile}>
                  去导入简历
                </button>
              )}
              {(error.code === "ai.not_configured" ||
                error.code.startsWith("ai.") ||
                error.code === "secret.store_error") &&
                onOpenModelSettings && (
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    onClick={onOpenModelSettings}
                  >
                    前往模型设置
                  </button>
                )}
              {friendlyAiErr?.actionUrl && friendlyAiErr.actionLabel && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => void openExternalUrl(friendlyAiErr.actionUrl!)}
                >
                  {friendlyAiErr.actionLabel} ↗
                </button>
              )}
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void handleAnalyze(Boolean(insight))}
              >
                重试
              </button>
            </div>
          </div>
        )}

        {!insight && !analyzing && !loadingCached && !error && (
          <div className="empty-state" style={{ padding: "1.25rem 0.5rem" }}>
            <p className="muted" style={{ margin: 0 }}>
              点击上方「✨ AI 匹配度分析」，结合你的简历生成匹配度结论、欠缺能力与打招呼语草稿。
            </p>
          </div>
        )}

        {insight && (
          <div
            style={{ display: "flex", flexDirection: "column", gap: "1rem", marginTop: "0.75rem" }}
          >
            {/* 综合匹配度 & 结论 */}
            {(() => {
              const verdictMeta = getVerdictMeta(insight.result.verdict);
              return (
                <div
                  style={{
                    padding: "0.9rem 1rem",
                    borderRadius: "10px",
                    background: "var(--surface-subtle)",
                    border: "1px solid var(--border)",
                  }}
                >
                  <div className="config-title-row">
                    <strong style={{ fontSize: "1.2rem" }}>
                      综合匹配度：{insight.result.overall_score} / 100
                    </strong>
                    <span className={`badge ${verdictMeta.className}`}>{verdictMeta.label}</span>
                    {insight.cached && <span className="badge">缓存结果</span>}
                    <span className="muted" style={{ fontSize: "0.8rem", marginLeft: "auto" }}>
                      模型：{insight.model_id}
                    </span>
                  </div>
                  <p style={{ margin: "0.45rem 0 0" }}>{insight.result.verdict_summary}</p>
                </div>
              );
            })()}

            {/* 已满足的要求 */}
            <div>
              <h4 style={{ margin: "0 0 0.5rem" }}>
                已满足的要求（{insight.result.matched_requirements.length}）
              </h4>
              {insight.result.matched_requirements.length === 0 ? (
                <p className="muted" style={{ margin: 0 }}>
                  暂无明确匹配项
                </p>
              ) : (
                <ul className="config-list">
                  {insight.result.matched_requirements.map((item, idx) => (
                    <li
                      key={`${item.requirement}-${idx}`}
                      style={{
                        padding: "0.65rem 0.85rem",
                        borderRadius: "8px",
                        border: "1px solid var(--border)",
                        background: "var(--surface-subtle)",
                      }}
                    >
                      <div style={{ fontWeight: 600 }}>✅ {item.requirement}</div>
                      <div className="muted" style={{ fontSize: "0.86rem", marginTop: "0.2rem" }}>
                        简历证据：{item.resume_evidence}
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            {/* 欠缺的能力 */}
            <div>
              <h4 style={{ margin: "0 0 0.5rem" }}>
                欠缺的能力（{insight.result.missing_skills.length}）
              </h4>
              {insight.result.missing_skills.length === 0 ? (
                <p className="muted" style={{ margin: 0 }}>
                  未发现明显能力缺口
                </p>
              ) : (
                <ul className="config-list">
                  {insight.result.missing_skills.map((gap, idx) => {
                    const hard = isHardImportance(gap.importance);
                    return (
                      <li
                        key={`${gap.skill}-${idx}`}
                        style={{
                          padding: "0.7rem 0.9rem",
                          borderRadius: "8px",
                          border: "1px solid var(--border)",
                          background: "var(--surface-subtle)",
                        }}
                      >
                        <div className="config-title-row">
                          <strong>{gap.skill}</strong>
                          <span className={`badge ${hard ? "status-error" : "badge-warn"}`}>
                            {hard ? "硬性要求" : "加分项"}
                          </span>
                        </div>
                        <div
                          className="muted"
                          style={{ fontSize: "0.86rem", marginTop: "0.25rem" }}
                        >
                          JD 原文依据：{gap.jd_evidence}
                        </div>
                        <div style={{ fontSize: "0.88rem", marginTop: "0.25rem" }}>
                          补齐建议：{gap.suggestion}
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>

            {/* 公司吸引力 + AI 推断免责提示 */}
            <div
              style={{
                padding: "0.9rem 1rem",
                borderRadius: "10px",
                border: "1px solid var(--border)",
              }}
            >
              <h4 style={{ margin: "0 0 0.45rem" }}>公司吸引力与客观评估</h4>
              <p style={{ margin: "0 0 0.5rem" }}>
                {insight.result.company_attractiveness.summary}
              </p>
              <p className="muted" style={{ margin: "0 0 0.65rem", fontSize: "0.88rem" }}>
                薪资竞争力：{insight.result.company_attractiveness.salary_competitiveness}
              </p>

              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                  gap: "0.75rem",
                }}
              >
                <div>
                  <strong style={{ fontSize: "0.88rem", color: "var(--success)" }}>亮点</strong>
                  <ul style={{ margin: "0.35rem 0 0", paddingLeft: "1.2rem", fontSize: "0.88rem" }}>
                    {insight.result.company_attractiveness.highlights.map((h, i) => (
                      <li key={i}>{h}</li>
                    ))}
                  </ul>
                </div>
                <div>
                  <strong style={{ fontSize: "0.88rem", color: "var(--warn)" }}>客观风险</strong>
                  <ul style={{ margin: "0.35rem 0 0", paddingLeft: "1.2rem", fontSize: "0.88rem" }}>
                    {insight.result.company_attractiveness.risks.map((r, i) => (
                      <li key={i}>{r}</li>
                    ))}
                  </ul>
                </div>
              </div>

              <div className="hint-warn" role="note" aria-label="AI 推断免责提示">
                <span>
                  ⚠️ 免责提示：
                  {insight.result.company_attractiveness.disclaimer ||
                    "以上公司吸引力与风险分析基于 JD 及 AI 推断，仅供参考，请以公开工商信息和面试核实为准。"}
                </span>
              </div>
            </div>

            {/* 职位前景与行动建议 */}
            <div>
              <h4 style={{ margin: "0 0 0.35rem" }}>职位前景与行动建议</h4>
              <p style={{ margin: "0 0 0.5rem" }}>{insight.result.career_outlook}</p>
              {insight.result.action_suggestions.length > 0 && (
                <ol style={{ margin: 0, paddingLeft: "1.25rem", fontSize: "0.9rem" }}>
                  {insight.result.action_suggestions.map((step, i) => (
                    <li key={i} style={{ marginBottom: "0.25rem" }}>
                      {step}
                    </li>
                  ))}
                </ol>
              )}
            </div>

            {/* 打招呼语草稿 */}
            {insight.result.greeting_draft && (
              <div
                style={{
                  padding: "0.9rem 1rem",
                  borderRadius: "10px",
                  border: "1px solid var(--border)",
                  background: "var(--surface-subtle)",
                }}
              >
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    gap: "0.5rem",
                    flexWrap: "wrap",
                    marginBottom: "0.5rem",
                  }}
                >
                  <strong>打招呼语草稿</strong>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => void handleCopyGreeting(insight.result.greeting_draft!)}
                  >
                    {copiedGreeting ? "✓ 已复制" : "一键复制打招呼语"}
                  </button>
                </div>
                <p style={{ margin: "0 0 0.5rem", whiteSpace: "pre-wrap", fontSize: "0.9rem" }}>
                  {insight.result.greeting_draft}
                </p>
                <div className="muted" style={{ fontSize: "0.8rem" }}>
                  请复制到原招聘平台手动发送，JobFinder 不会自动代发任何沟通消息。
                </div>
              </div>
            )}
          </div>
        )}
      </div>

      {/* 完整 JD 正文 */}
      <div className="card">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "0.75rem",
            marginBottom: "0.65rem",
          }}
        >
          <h3 style={{ margin: 0 }}>完整职位描述（JD）</h3>
          {job.source !== "manual" && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              disabled={refreshingDetail}
              onClick={handleRefreshRemote}
            >
              {refreshingDetail ? "正在拉取..." : "重新拉取 JD"}
            </button>
          )}
        </div>
        {detailError && (
          <div className="result-card error" role="alert" style={{ marginBottom: "0.75rem" }}>
            <div>
              <strong>拉取完整 JD 失败</strong>
              <p>{detailError.message}</p>
            </div>
            <div className="result-actions">
              {detailError.code === "source.not_logged_in" && (
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => void sourceLogin(job.source)}
                >
                  打开平台登录窗口
                </button>
              )}
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={refreshingDetail}
                onClick={handleRefreshRemote}
              >
                重试拉取
              </button>
            </div>
          </div>
        )}
        {refreshingDetail && !job.description.trim() ? (
          <p className="muted" style={{ margin: 0 }}>
            正在从原平台加载完整职位描述（JD）...
          </p>
        ) : (
          <div style={{ whiteSpace: "pre-wrap", fontSize: "0.92rem", lineHeight: 1.65 }}>
            {job.description || "暂无职位描述（可点击右上角「重新拉取 JD」或前往原平台查看）"}
          </div>
        )}
      </div>
    </section>
  );
}
