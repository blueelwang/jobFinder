import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  normalizeAppError,
  openExternalUrl,
  skillMapGenerate,
  skillMapList,
  type AppErrorPayload,
  type FilteredRequirement,
  type SkillMapReport,
  type SkillTagItem,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

export interface SkillMapPageProps {
  onOpenModelSettings?: () => void;
  onStartQuizWithSkills?: (skills: string[]) => void;
}

interface CategoryMeta {
  key: string;
  label: string;
  order: number;
}

const CATEGORY_META: Record<string, CategoryMeta> = {
  language: { key: "language", label: "编程语言", order: 1 },
  framework: { key: "framework", label: "框架与库", order: 2 },
  tool: { key: "tool", label: "工具与基础设施", order: 3 },
  domain: { key: "domain", label: "领域知识与架构", order: 4 },
  soft_skill: { key: "soft_skill", label: "工程与软技能", order: 5 },
};

const REASON_META: Record<string, { label: string; badgeClass: string }> = {
  low_frequency: { label: "低频离群", badgeClass: "status-muted" },
  level_mismatch: { label: "能力与级别不符", badgeClass: "badge-warn" },
  stack_stuffing: { label: "技术栈堆砌", badgeClass: "badge-warn" },
  timeline_conflict: { label: "时间矛盾", badgeClass: "status-error" },
  discriminatory: { label: "涉嫌违规歧视", badgeClass: "status-error" },
  vague: { label: "空泛描述", badgeClass: "status-muted" },
};

function formatTime(unixSeconds: number): string {
  if (!Number.isFinite(unixSeconds) || unixSeconds <= 0) {
    return "刚刚";
  }
  const date = new Date(unixSeconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return "刚刚";
  }
  return date.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(100, Math.round(value)));
}

function parseExtraJds(raw: string): string[] {
  return raw
    .split(/\r?\n?\s*---+\s*\r?\n?/)
    .map((chunk) => chunk.trim())
    .filter((chunk) => chunk.length > 0);
}

function groupTagsByCategory(
  tags: SkillTagItem[],
): Array<{ key: string; label: string; items: SkillTagItem[] }> {
  const buckets = new Map<string, { label: string; order: number; items: SkillTagItem[] }>();
  for (const tag of tags) {
    const meta = CATEGORY_META[tag.category] ?? {
      key: tag.category || "other",
      label: "其他能力",
      order: 99,
    };
    const existing = buckets.get(meta.key);
    if (existing) {
      existing.items.push(tag);
    } else {
      buckets.set(meta.key, { label: meta.label, order: meta.order, items: [tag] });
    }
  }
  return Array.from(buckets.entries())
    .sort((a, b) => a[1].order - b[1].order)
    .map(([key, bucket]) => ({
      key,
      label: bucket.label,
      items: [...bucket.items].sort((x, y) => y.frequency_percent - x.frequency_percent),
    }));
}

function renderReasonBadge(item: FilteredRequirement) {
  const meta = REASON_META[item.reason_type] ?? {
    label: item.reason_type || "不合理要求",
    badgeClass: "badge-warn",
  };
  return <span className={`badge ${meta.badgeClass}`}>{meta.label}</span>;
}

export function SkillMapPage({ onOpenModelSettings, onStartQuizWithSkills }: SkillMapPageProps) {
  const [keyword, setKeyword] = useState("");
  const [city, setCity] = useState("");
  const [extraJdsText, setExtraJdsText] = useState("");

  const [reports, setReports] = useState<SkillMapReport[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loadingList, setLoadingList] = useState(true);
  const [generating, setGenerating] = useState(false);
  const [error, setError] = useState<AppErrorPayload | null>(null);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const list = await skillMapList();
        if (cancelled) return;
        setReports(list);
        if (list.length > 0) {
          setSelectedId((prev) => prev ?? list[0].id);
        }
      } catch (err) {
        if (!cancelled) {
          setError(normalizeAppError(err));
        }
      } finally {
        if (!cancelled) {
          setLoadingList(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const activeReport = useMemo(
    () => reports.find((item) => item.id === selectedId) ?? reports[0] ?? null,
    [reports, selectedId],
  );

  const groupedTags = useMemo(
    () => (activeReport ? groupTagsByCategory(activeReport.tags) : []),
    [activeReport],
  );

  const missingSkills = useMemo(
    () => (activeReport ? activeReport.tags.filter((t) => !t.user_has).map((t) => t.name) : []),
    [activeReport],
  );

  const ownedCount = useMemo(
    () => (activeReport ? activeReport.tags.filter((t) => t.user_has).length : 0),
    [activeReport],
  );

  const handleGenerate = async (e: FormEvent) => {
    e.preventDefault();
    const trimmedKeyword = keyword.trim();
    if (!trimmedKeyword) {
      setError({ code: "core.invalid_input", message: "请输入职位关键词或职位名称。" });
      return;
    }

    setGenerating(true);
    setError(null);
    try {
      const extraJds = parseExtraJds(extraJdsText);
      const report = await skillMapGenerate({
        keyword: trimmedKeyword,
        city: city.trim() || undefined,
        extra_jds: extraJds.length > 0 ? extraJds : undefined,
      });
      setReports((prev) => [report, ...prev.filter((r) => r.id !== report.id)]);
      setSelectedId(report.id);
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setGenerating(false);
    }
  };

  const renderError = () => {
    if (!error) return null;
    const isAiError = error.code.startsWith("ai.");
    const friendly = isAiError ? toFriendlyAiError(error) : null;

    return (
      <div className="result-card error" role="alert" style={{ marginBottom: "1rem" }}>
        <div>
          <strong>{friendly ? friendly.title : "生成能力画像失败"}</strong>
          <p>{friendly ? friendly.suggestion : error.message}</p>
        </div>
        <div className="result-actions">
          {friendly?.actionUrl && friendly.actionLabel && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => void openExternalUrl(friendly.actionUrl!)}
            >
              {friendly.actionLabel} ↗
            </button>
          )}
          {onOpenModelSettings && (isAiError || error.code === "ai.not_configured") && (
            <button type="button" className="btn btn-primary btn-sm" onClick={onOpenModelSettings}>
              前往模型设置
            </button>
          )}
        </div>
      </div>
    );
  };

  return (
    <section className="skill-map-page" aria-label="能力标签">
      <header className="page-header">
        <div>
          <h2>岗位能力标签画像</h2>
          <p className="muted">
            聚合同类岗位真实 JD，归一化技术标签并自动剔除离群、堆砌与涉嫌歧视的不合理要求
          </p>
        </div>
      </header>

      <form className="card" onSubmit={handleGenerate} style={{ marginBottom: "1rem" }}>
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
            gap: "0.75rem",
            alignItems: "end",
          }}
        >
          <div>
            <label htmlFor="skill-map-keyword" className="field-label" style={{ marginTop: 0 }}>
              职位关键词 / 职位名
            </label>
            <input
              id="skill-map-keyword"
              type="text"
              className="text-input"
              placeholder="如：Rust 后端、前端开发"
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
            />
          </div>

          <div>
            <label htmlFor="skill-map-city" className="field-label" style={{ marginTop: 0 }}>
              城市（可选）
            </label>
            <input
              id="skill-map-city"
              type="text"
              className="text-input"
              placeholder="如：杭州、上海（留空不限）"
              value={city}
              onChange={(e) => setCity(e.target.value)}
            />
          </div>

          <div style={{ display: "flex", justifyContent: "flex-end" }}>
            <button type="submit" className="btn btn-primary" disabled={generating}>
              {generating ? "正在分析生成..." : "生成能力画像"}
            </button>
          </div>
        </div>

        <details className="advanced-box">
          <summary>额外粘贴 JD 样本（每段以 --- 分隔，可选）</summary>
          <div className="advanced-content">
            <label htmlFor="skill-map-extra-jds" className="field-label" style={{ marginTop: 0 }}>
              补充 JD 原文（多份 JD 之间用单独一行的 --- 分隔）
            </label>
            <textarea
              id="skill-map-extra-jds"
              className="text-input"
              rows={5}
              placeholder={"岗位 1 的 JD 内容...\n---\n岗位 2 的 JD 内容..."}
              value={extraJdsText}
              onChange={(e) => setExtraJdsText(e.target.value)}
              style={{ resize: "vertical", fontFamily: "inherit" }}
            />
          </div>
        </details>
      </form>

      {renderError()}

      {reports.length > 0 && (
        <div className="card" style={{ marginBottom: "1rem" }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              marginBottom: "0.6rem",
              gap: "0.5rem",
              flexWrap: "wrap",
            }}
          >
            <strong style={{ fontSize: "0.95rem" }}>历史能力画像（{reports.length}）</strong>
            <span className="muted" style={{ fontSize: "0.82rem" }}>
              点击切换查看已生成的岗位能力报告
            </span>
          </div>
          <div style={{ display: "flex", flexWrap: "wrap", gap: "0.5rem" }}>
            {reports.map((item) => {
              const isSelected = activeReport?.id === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`btn btn-sm ${isSelected ? "btn-primary" : "btn-secondary"}`}
                  onClick={() => setSelectedId(item.id)}
                  aria-pressed={isSelected}
                >
                  {item.keyword}
                  {item.city ? ` · ${item.city}` : ""}（{item.sample_count}份 ·{" "}
                  {formatTime(item.created_at)}）
                </button>
              );
            })}
          </div>
        </div>
      )}

      {loadingList ? (
        <div className="card empty-state">
          <p className="muted">正在加载历史能力画像...</p>
        </div>
      ) : !activeReport ? (
        <div className="card empty-state">
          <h3>还没有能力画像报告</h3>
          <p className="muted">
            输入目标职位关键词（也可粘贴额外 JD
            样本），点击「生成能力画像」查看市场真实要求与简历对照。
          </p>
        </div>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: "1rem" }}>
          <article className="card">
            <div
              style={{
                display: "flex",
                alignItems: "flex-start",
                justifyContent: "space-between",
                gap: "1rem",
                flexWrap: "wrap",
              }}
            >
              <div>
                <div className="config-title-row">
                  <h3 style={{ margin: 0 }}>{activeReport.keyword} 能力画像</h3>
                  {activeReport.city && (
                    <span className="badge badge-accent">{activeReport.city}</span>
                  )}
                </div>
                <div className="config-meta">
                  <span>样本 JD：{activeReport.sample_count} 份</span>
                  <span>
                    所用模型：<code>{activeReport.model_id}</code>
                  </span>
                  <span>
                    简历对照：已具备 {ownedCount} / {activeReport.tags.length} 项
                  </span>
                  <span>生成时间：{formatTime(activeReport.created_at)}</span>
                </div>
              </div>

              <button
                type="button"
                className="btn btn-primary"
                disabled={missingSkills.length === 0}
                onClick={() => onStartQuizWithSkills?.(missingSkills)}
                title={
                  missingSkills.length === 0
                    ? "当前画像中的技能你均已具备"
                    : `针对 ${missingSkills.join("、")} 生成测验`
                }
              >
                针对欠缺技能生成测验
                {missingSkills.length > 0 ? `（${missingSkills.length} 项）` : ""}
              </button>
            </div>

            <p
              style={{
                marginTop: "0.9rem",
                marginBottom: 0,
                padding: "0.75rem 0.9rem",
                borderRadius: "8px",
                background: "var(--surface-subtle)",
                fontSize: "0.93rem",
              }}
            >
              {activeReport.summary}
            </p>
          </article>

          <article className="card">
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: "0.75rem",
                flexWrap: "wrap",
                marginBottom: "1rem",
              }}
            >
              <h3 style={{ margin: 0 }}>核心能力标签（按类别分组）</h3>
              <div className="badges">
                <span className="badge status-ok">已具备 {ownedCount}</span>
                <span className="badge badge-warn">待补齐 {missingSkills.length}</span>
              </div>
            </div>

            {groupedTags.length === 0 ? (
              <p className="muted">本次报告未提取到能力标签。</p>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: "1.25rem" }}>
                {groupedTags.map((group) => (
                  <section key={group.key} aria-label={group.label}>
                    <h4
                      style={{
                        margin: "0 0 0.65rem",
                        fontSize: "0.95rem",
                        color: "var(--muted)",
                        borderBottom: "1px solid var(--border)",
                        paddingBottom: "0.35rem",
                      }}
                    >
                      {group.label}（{group.items.length}）
                    </h4>

                    <div
                      style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fill, minmax(270px, 1fr))",
                        gap: "0.75rem",
                      }}
                    >
                      {group.items.map((tag) => {
                        const freq = clampPercent(tag.frequency_percent);
                        const req = clampPercent(tag.required_percent);
                        return (
                          <div
                            key={`${group.key}-${tag.name}`}
                            style={{
                              border: "1px solid var(--border)",
                              borderRadius: "10px",
                              padding: "0.85rem",
                              background: "var(--surface-subtle)",
                              display: "flex",
                              flexDirection: "column",
                              gap: "0.5rem",
                            }}
                          >
                            <div
                              style={{
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "space-between",
                                gap: "0.5rem",
                              }}
                            >
                              <strong style={{ fontSize: "0.98rem" }}>{tag.name}</strong>
                              <span
                                className={`badge ${tag.user_has ? "status-ok" : "badge-warn"}`}
                              >
                                {tag.user_has ? "已具备" : "待补齐"}
                              </span>
                            </div>

                            {tag.aliases.length > 0 && (
                              <div className="badges" aria-label="同义归一化别名">
                                <span className="muted" style={{ fontSize: "0.78rem" }}>
                                  别名：
                                </span>
                                {tag.aliases.map((alias) => (
                                  <span key={alias} className="badge">
                                    {alias}
                                  </span>
                                ))}
                              </div>
                            )}

                            <div>
                              <div
                                style={{
                                  display: "flex",
                                  justifyContent: "space-between",
                                  fontSize: "0.82rem",
                                  marginBottom: "0.25rem",
                                }}
                              >
                                <span>出现频率</span>
                                <strong>{freq}%</strong>
                              </div>
                              <div
                                role="progressbar"
                                aria-label={`${tag.name} 出现频率`}
                                aria-valuenow={freq}
                                aria-valuemin={0}
                                aria-valuemax={100}
                                style={{
                                  height: "8px",
                                  borderRadius: "999px",
                                  background: "var(--border)",
                                  overflow: "hidden",
                                }}
                              >
                                <div
                                  style={{
                                    width: `${freq}%`,
                                    height: "100%",
                                    background: tag.user_has ? "var(--success)" : "var(--accent)",
                                    borderRadius: "999px",
                                  }}
                                />
                              </div>
                            </div>

                            <div
                              style={{
                                display: "flex",
                                justifyContent: "space-between",
                                fontSize: "0.82rem",
                                color: "var(--muted)",
                              }}
                            >
                              <span>硬性要求占比</span>
                              <span>{req}%</span>
                            </div>

                            {tag.source_job_titles.length > 0 && (
                              <div className="muted" style={{ fontSize: "0.78rem" }}>
                                常见岗位：{tag.source_job_titles.slice(0, 3).join("、")}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </section>
                ))}
              </div>
            )}
          </article>

          <article
            className="card"
            aria-label="已剔除的不合理要求"
            style={{
              borderColor: activeReport.filtered_out.length > 0 ? "var(--warn)" : "var(--border)",
            }}
          >
            <div style={{ marginBottom: "0.75rem" }}>
              <h3 style={{ margin: "0 0 0.25rem" }}>
                已剔除的不合理要求（{activeReport.filtered_out.length}）
              </h3>
              <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                以下 JD 条款已被自动过滤，不计入真实岗位核心能力画像，帮你识别招聘水分与违规门槛
              </p>
            </div>

            {activeReport.filtered_out.length === 0 ? (
              <p className="muted" style={{ margin: 0 }}>
                本次样本中未检测到明显不合理或违规要求。
              </p>
            ) : (
              <ul className="config-list">
                {activeReport.filtered_out.map((item, idx) => (
                  <li
                    key={`${item.reason_type}-${idx}`}
                    style={{
                      border: "1px solid var(--border)",
                      borderRadius: "10px",
                      padding: "0.8rem 0.95rem",
                      background: "var(--surface-subtle)",
                      display: "flex",
                      flexDirection: "column",
                      gap: "0.35rem",
                    }}
                  >
                    <div className="config-title-row">
                      {renderReasonBadge(item)}
                      <strong>{item.requirement}</strong>
                    </div>
                    <p className="muted" style={{ margin: 0, fontSize: "0.86rem" }}>
                      {item.explanation}
                    </p>
                  </li>
                ))}
              </ul>
            )}
          </article>
        </div>
      )}
    </section>
  );
}
