import { useCallback, useEffect, useState } from "react";
import {
  listenResumeReviewProgress,
  normalizeAppError,
  resumeReview,
  resumeReviewHistory,
  type AppErrorPayload,
  type ResumeReviewProgress,
  type ResumeReviewResponse,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

export interface ResumeReviewPageProps {
  onGoProfile?: () => void;
  onOpenModelSettings?: () => void;
}

const DIMENSION_LABELS: Record<string, string> = {
  completeness: "内容完整度",
  relevance: "经历相关性",
  quantification: "成果量化",
  skills: "技能呈现",
  structure: "结构与表达",
};

function getDimensionLabel(raw: string): string {
  return DIMENSION_LABELS[raw.toLowerCase()] ?? raw;
}

function clampScore(score: number): number {
  if (!Number.isFinite(score)) {
    return 0;
  }
  return Math.max(0, Math.min(100, Math.round(score)));
}

function scoreColor(score: number): string {
  if (score >= 80) {
    return "var(--success)";
  }
  if (score >= 60) {
    return "var(--warn)";
  }
  return "var(--danger)";
}

function priorityMeta(priority: string): { label: string; badgeClass: string } {
  const norm = priority.trim().toLowerCase();
  if (norm === "high" || norm === "p0" || norm === "高" || norm === "高优先级") {
    return { label: "高优先级", badgeClass: "badge status-error" };
  }
  if (norm === "medium" || norm === "p1" || norm === "中" || norm === "中优先级") {
    return { label: "中优先级", badgeClass: "badge status-warn" };
  }
  if (norm === "low" || norm === "p2" || norm === "低" || norm === "低优先级") {
    return { label: "低优先级", badgeClass: "badge status-muted" };
  }
  return { label: priority || "建议", badgeClass: "badge" };
}

function formatTime(ts: number): string {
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

const REVIEW_STAGE_STEPS: {
  key: "preparing" | "checking_cache" | "calling_ai" | "saving";
  label: string;
}[] = [
  { key: "preparing", label: "1. 准备简历" },
  { key: "checking_cache", label: "2. 检查缓存" },
  { key: "calling_ai", label: "3. AI 深度诊断" },
  { key: "saving", label: "4. 生成报告" },
];

function reviewStageIndex(stage: ResumeReviewProgress["stage"]): number {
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

function getReviewWaitSubHint(elapsedSec: number): string {
  if (elapsedSec < 6) {
    return "正在从内容完整度、经历相关性、成果量化等 5 个维度分析你的简历...";
  }
  if (elapsedSec < 15) {
    return "正在定位缺少数据支撑的经历与可提升的技术表达...";
  }
  if (elapsedSec < 30) {
    return "正在逐条生成可复制的「原句 → 建议改写」优化方案...";
  }
  return "模型仍在深度思考中（长简历或推理模型耗时稍长，请稍候，超时会自动提示）...";
}

export function ResumeReviewPage({ onGoProfile, onOpenModelSettings }: ResumeReviewPageProps) {
  const [targetRole, setTargetRole] = useState<string>("");
  const [forceRefresh, setForceRefresh] = useState<boolean>(false);

  const [history, setHistory] = useState<ResumeReviewResponse[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loadingHistory, setLoadingHistory] = useState<boolean>(true);
  const [running, setRunning] = useState<boolean>(false);
  const [reviewProgress, setReviewProgress] = useState<ResumeReviewProgress | null>(null);
  const [reviewElapsedSec, setReviewElapsedSec] = useState<number>(0);
  const [error, setError] = useState<AppErrorPayload | null>(null);
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);

  const loadHistory = useCallback(async () => {
    setLoadingHistory(true);
    try {
      const list = await resumeReviewHistory();
      setHistory(list);
      setSelectedId((prev) => {
        if (prev && list.some((item) => item.record_id === prev)) {
          return prev;
        }
        return list[0]?.record_id ?? null;
      });
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setLoadingHistory(false);
    }
  }, []);

  useEffect(() => {
    void loadHistory();
  }, [loadHistory]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void listenResumeReviewProgress((progress) => {
      if (active) {
        setReviewProgress(progress);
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
    if (!running) {
      setReviewElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      setReviewElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [running]);

  const handleRunReview = async () => {
    setRunning(true);
    setError(null);
    setCopiedIdx(null);
    setReviewProgress({
      stage: "preparing",
      percent: 12,
      message: "正在加载本地简历与目标岗位，准备启动 AI 诊断...",
    });
    try {
      const response = await resumeReview({
        target_role: targetRole.trim() || undefined,
        force_refresh: forceRefresh,
      });
      setHistory((prev) => {
        const filtered = prev.filter((item) => item.record_id !== response.record_id);
        return [response, ...filtered];
      });
      setSelectedId(response.record_id);
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setRunning(false);
      setReviewProgress(null);
    }
  };

  const handleCopySuggestion = async (text: string, idx: number) => {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
      setCopiedIdx(idx);
      window.setTimeout(() => {
        setCopiedIdx((curr) => (curr === idx ? null : curr));
      }, 2000);
    } catch {
      setCopiedIdx(idx);
    }
  };

  const activeReport = history.find((item) => item.record_id === selectedId) ?? history[0] ?? null;

  const displayedReviewPercent = reviewProgress
    ? reviewProgress.stage === "calling_ai"
      ? Math.min(88, Math.max(reviewProgress.percent, 50 + Math.floor(reviewElapsedSec * 1.4)))
      : reviewProgress.percent
    : 0;

  const renderErrorCard = (err: AppErrorPayload) => {
    if (err.code === "profile.no_resume") {
      return (
        <section className="card result-card error" role="alert">
          <div>
            <strong>尚未导入简历</strong>
            <p>请先前往「简历档案」上传简历文件或粘贴简历正文，再进行 AI 简历诊断。</p>
          </div>
          {onGoProfile && (
            <div className="result-actions">
              <button type="button" className="btn btn-primary btn-sm" onClick={onGoProfile}>
                前往导入简历
              </button>
            </div>
          )}
        </section>
      );
    }

    if (err.code === "ai.not_configured") {
      return (
        <section className="card result-card error" role="alert">
          <div>
            <strong>尚未配置 AI 模型</strong>
            <p>请先在「模型配置」中填写并测试可用的 API Key，即可开启 AI 简历诊断。</p>
          </div>
          {onOpenModelSettings && (
            <div className="result-actions">
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={onOpenModelSettings}
              >
                前往配置 AI 模型
              </button>
            </div>
          )}
        </section>
      );
    }

    const friendly = err.code.startsWith("ai.") ? toFriendlyAiError(err) : null;
    return (
      <section className="card result-card error" role="alert">
        <div>
          <strong>{friendly?.title ?? "简历诊断失败"}</strong>
          <p>{friendly?.suggestion ?? err.message}</p>
        </div>
        <div className="result-actions">
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={running}
            onClick={() => void handleRunReview()}
          >
            重试
          </button>
          {onOpenModelSettings && err.code.startsWith("ai.") && (
            <button type="button" className="btn btn-ghost btn-sm" onClick={onOpenModelSettings}>
              检查模型配置
            </button>
          )}
        </div>
      </section>
    );
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem" }}>
      <header className="page-header" style={{ marginBottom: 0 }}>
        <div>
          <h2>AI 简历诊断</h2>
          <p className="muted" style={{ margin: 0 }}>
            从 5 个核心维度评估简历质量，输出可复制的「原句 → 建议改写」优化方案。
          </p>
        </div>
      </header>

      {/* 顶部诊断触发栏 */}
      <section className="card" aria-label="简历诊断配置">
        <label className="field-label" htmlFor="review-target-role" style={{ marginTop: 0 }}>
          目标岗位方向（可选，留空自动使用求职偏好）
        </label>
        <div className="input-row" style={{ flexWrap: "wrap" }}>
          <input
            id="review-target-role"
            type="text"
            className="text-input"
            placeholder="例如：高级前端工程师 / Rust 后端工程师"
            value={targetRole}
            onChange={(e) => setTargetRole(e.target.value)}
            style={{ minWidth: "240px" }}
          />
          <button
            type="button"
            className="btn btn-primary"
            disabled={running}
            onClick={() => void handleRunReview()}
          >
            {running ? "正在诊断简历..." : "开始 AI 简历诊断"}
          </button>
        </div>

        <label
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: "0.45rem",
            marginTop: "0.75rem",
            fontSize: "0.88rem",
            cursor: "pointer",
          }}
        >
          <input
            type="checkbox"
            checked={forceRefresh}
            onChange={(e) => setForceRefresh(e.target.checked)}
          />
          <span>强制重新分析（忽略缓存）</span>
        </label>

        {running && reviewProgress && (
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
                marginBottom: "0.45rem",
              }}
            >
              <strong style={{ fontSize: "0.92rem" }}>{reviewProgress.message}</strong>
              <span className="muted" style={{ fontSize: "0.84rem", whiteSpace: "nowrap" }}>
                {displayedReviewPercent}% · 已用 {reviewElapsedSec} 秒
              </span>
            </div>
            <div
              role="progressbar"
              aria-label="AI 简历诊断进度"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={displayedReviewPercent}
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
                  width: `${Math.min(100, Math.max(5, displayedReviewPercent))}%`,
                  background: "var(--accent)",
                  transition: "width 300ms ease",
                }}
              />
            </div>
            {reviewProgress.stage === "calling_ai" && (
              <p className="muted" style={{ margin: "0.5rem 0 0", fontSize: "0.84rem" }}>
                {getReviewWaitSubHint(reviewElapsedSec)}
              </p>
            )}
            <div className="badges" style={{ marginTop: "0.6rem" }}>
              {REVIEW_STAGE_STEPS.map((step, idx) => {
                const currentIdx = reviewStageIndex(reviewProgress.stage);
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
      </section>

      {error && renderErrorCard(error)}

      {loadingHistory ? (
        <section className="card" aria-busy="true">
          正在加载历史诊断记录...
        </section>
      ) : !activeReport ? (
        <section className="card empty-state">
          <h3>还没有简历诊断报告</h3>
          <p className="muted">
            点击上方「开始 AI
            简历诊断」，系统将基于您的最新简历与目标岗位生成多维度评分与逐条改写建议。
          </p>
          {onGoProfile && (
            <button type="button" className="btn btn-secondary" onClick={onGoProfile}>
              检查或导入简历档案
            </button>
          )}
        </section>
      ) : (
        <>
          {/* 历史评分切换列表 */}
          {history.length > 0 && (
            <section className="card" aria-label="历史诊断记录">
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  marginBottom: "0.65rem",
                }}
              >
                <h3 style={{ margin: 0, fontSize: "0.98rem" }}>
                  历史诊断记录（共 {history.length} 次）
                </h3>
                <span className="muted" style={{ fontSize: "0.82rem" }}>
                  点击可切换查看不同版本报告及分数变化
                </span>
              </div>
              <div style={{ display: "flex", gap: "0.6rem", flexWrap: "wrap" }}>
                {history.map((item, idx) => {
                  const isActive = item.record_id === activeReport.record_id;
                  const older = history[idx + 1];
                  const delta = older
                    ? item.result.overall_score - older.result.overall_score
                    : null;
                  return (
                    <button
                      key={item.record_id}
                      type="button"
                      onClick={() => {
                        setSelectedId(item.record_id);
                        setCopiedIdx(null);
                      }}
                      style={{
                        textAlign: "left",
                        padding: "0.55rem 0.8rem",
                        borderRadius: "10px",
                        border: isActive ? "1.5px solid var(--accent)" : "1px solid var(--border)",
                        background: isActive ? "var(--accent-bg)" : "var(--surface-subtle)",
                        color: "var(--text)",
                        cursor: "pointer",
                        display: "flex",
                        flexDirection: "column",
                        gap: "0.2rem",
                      }}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: "0.45rem" }}>
                        <strong>{clampScore(item.result.overall_score)} 分</strong>
                        {delta !== null ? (
                          <span
                            className={`badge ${
                              delta > 0 ? "status-ok" : delta < 0 ? "status-error" : "status-muted"
                            }`}
                          >
                            {delta > 0 ? `+${delta} 分` : delta < 0 ? `${delta} 分` : "持平"}
                          </span>
                        ) : (
                          <span className="badge status-muted">首次诊断</span>
                        )}
                      </div>
                      <span style={{ fontSize: "0.82rem" }}>
                        {item.result.target_role || "默认目标岗位"}
                      </span>
                      <span className="muted" style={{ fontSize: "0.75rem" }}>
                        {formatTime(item.created_at)}
                      </span>
                    </button>
                  );
                })}
              </div>
            </section>
          )}

          {/* 综合评分总览 */}
          <section className="card" aria-label="综合评分概览">
            <div
              style={{
                display: "flex",
                alignItems: "flex-start",
                justifyContent: "space-between",
                gap: "1rem",
                flexWrap: "wrap",
              }}
            >
              <div style={{ display: "flex", gap: "1.5rem", flexWrap: "wrap" }}>
                <div>
                  <div className="muted" style={{ fontSize: "0.84rem" }}>
                    综合评分
                  </div>
                  <div
                    style={{
                      fontSize: "2.2rem",
                      fontWeight: 700,
                      lineHeight: 1.15,
                      color: scoreColor(activeReport.result.overall_score),
                    }}
                  >
                    {clampScore(activeReport.result.overall_score)}
                    <span style={{ fontSize: "0.95rem", fontWeight: 400, color: "var(--muted)" }}>
                      {" "}
                      / 100
                    </span>
                  </div>
                </div>
                <div>
                  <div className="muted" style={{ fontSize: "0.84rem" }}>
                    目标岗位匹配度（{activeReport.result.target_role || "通用技术岗"}）
                  </div>
                  <div
                    style={{
                      fontSize: "2.2rem",
                      fontWeight: 700,
                      lineHeight: 1.15,
                      color: scoreColor(activeReport.result.role_match_score),
                    }}
                  >
                    {clampScore(activeReport.result.role_match_score)}
                    <span style={{ fontSize: "0.95rem", fontWeight: 400, color: "var(--muted)" }}>
                      {" "}
                      / 100
                    </span>
                  </div>
                </div>
              </div>

              <div className="badges">
                <span className={`badge ${activeReport.cached ? "badge-accent" : "status-ok"}`}>
                  {activeReport.cached ? "命中缓存" : "实时分析"}
                </span>
                <span className="badge">模型：{activeReport.model_id}</span>
                {activeReport.created_at > 0 && (
                  <span className="badge">{formatTime(activeReport.created_at)}</span>
                )}
              </div>
            </div>

            {activeReport.result.summary && (
              <p
                style={{
                  margin: "0.9rem 0 0",
                  padding: "0.75rem 0.9rem",
                  borderRadius: "8px",
                  background: "var(--surface-subtle)",
                  fontSize: "0.93rem",
                }}
              >
                {activeReport.result.summary}
              </p>
            )}
          </section>

          {/* 5 个维度评分条 */}
          <section className="card" aria-label="多维度评分">
            <h3 style={{ margin: "0 0 0.85rem" }}>多维度评分与点评</h3>
            <div style={{ display: "flex", flexDirection: "column", gap: "0.9rem" }}>
              {activeReport.result.dimensions.map((dim) => {
                const value = clampScore(dim.score);
                return (
                  <div key={dim.dimension}>
                    <div
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "baseline",
                        marginBottom: "0.3rem",
                      }}
                    >
                      <strong>{getDimensionLabel(dim.dimension)}</strong>
                      <span style={{ fontWeight: 600, color: scoreColor(value) }}>
                        {value} / 100
                      </span>
                    </div>
                    <div
                      role="progressbar"
                      aria-label={getDimensionLabel(dim.dimension)}
                      aria-valuenow={value}
                      aria-valuemin={0}
                      aria-valuemax={100}
                      style={{
                        height: "8px",
                        borderRadius: "999px",
                        background: "var(--surface-subtle)",
                        border: "1px solid var(--border)",
                        overflow: "hidden",
                      }}
                    >
                      <div
                        style={{
                          width: `${value}%`,
                          height: "100%",
                          borderRadius: "999px",
                          background: scoreColor(value),
                        }}
                      />
                    </div>
                    {dim.comment && (
                      <p className="muted" style={{ margin: "0.35rem 0 0", fontSize: "0.88rem" }}>
                        {dim.comment}
                      </p>
                    )}
                  </div>
                );
              })}
            </div>
          </section>

          {/* 简历亮点 */}
          {activeReport.result.strengths.length > 0 && (
            <section className="card" aria-label="简历亮点">
              <h3 style={{ margin: "0 0 0.65rem" }}>简历亮点</h3>
              <ul
                style={{
                  margin: 0,
                  paddingLeft: "1.25rem",
                  display: "flex",
                  flexDirection: "column",
                  gap: "0.4rem",
                }}
              >
                {activeReport.result.strengths.map((item, idx) => (
                  <li key={`${item}-${idx}`} style={{ fontSize: "0.93rem" }}>
                    {item}
                  </li>
                ))}
              </ul>
            </section>
          )}

          {/* 逐条优化建议 */}
          <section className="card" aria-label="逐条优化建议">
            <h3 style={{ margin: "0 0 0.85rem" }}>
              逐条优化建议（{activeReport.result.suggestions.length} 条）
            </h3>
            {activeReport.result.suggestions.length === 0 ? (
              <p className="muted" style={{ margin: 0 }}>
                暂无需修改条目，简历表达整体较为完善。
              </p>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: "0.9rem" }}>
                {activeReport.result.suggestions.map((sug, idx) => {
                  const prio = priorityMeta(sug.priority);
                  return (
                    <article
                      key={`${sug.section}-${idx}`}
                      style={{
                        border: "1px solid var(--border)",
                        borderRadius: "10px",
                        padding: "0.95rem",
                        background: "var(--surface-subtle)",
                        display: "flex",
                        flexDirection: "column",
                        gap: "0.6rem",
                      }}
                    >
                      <div
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: "0.5rem",
                          flexWrap: "wrap",
                        }}
                      >
                        <div className="badges">
                          <span className="badge badge-accent">{sug.section}</span>
                          <span className={prio.badgeClass}>{prio.label}</span>
                        </div>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          onClick={() => void handleCopySuggestion(sug.suggested, idx)}
                        >
                          {copiedIdx === idx ? "已复制" : "复制建议句"}
                        </button>
                      </div>

                      <p style={{ margin: 0, fontSize: "0.9rem" }}>
                        <strong>问题原因：</strong>
                        {sug.issue}
                      </p>

                      <div
                        style={{
                          display: "grid",
                          gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))",
                          gap: "0.65rem",
                        }}
                      >
                        <div
                          style={{
                            padding: "0.65rem 0.8rem",
                            borderRadius: "8px",
                            background: "var(--danger-bg)",
                            border: "1px solid var(--border)",
                            fontSize: "0.88rem",
                          }}
                        >
                          <div
                            style={{
                              fontSize: "0.78rem",
                              fontWeight: 600,
                              color: "var(--danger)",
                              marginBottom: "0.25rem",
                            }}
                          >
                            原句
                          </div>
                          <del style={{ color: "var(--text)" }}>{sug.original}</del>
                        </div>

                        <div
                          style={{
                            padding: "0.65rem 0.8rem",
                            borderRadius: "8px",
                            background: "var(--success-bg)",
                            border: "1px solid var(--border)",
                            fontSize: "0.88rem",
                          }}
                        >
                          <div
                            style={{
                              fontSize: "0.78rem",
                              fontWeight: 600,
                              color: "var(--success)",
                              marginBottom: "0.25rem",
                            }}
                          >
                            → 建议改写
                          </div>
                          <span>{sug.suggested}</span>
                        </div>
                      </div>
                    </article>
                  );
                })}
              </div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
