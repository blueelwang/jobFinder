import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  normalizeAppError,
  openExternalUrl,
  quizAttempts,
  quizGenerate,
  quizList,
  quizSubmit,
  type AppErrorPayload,
  type QuestionType,
  type QuizAttemptReport,
  type QuizQuestion,
  type QuizRecord,
  type UserAnswer,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

export interface SkillQuizPageProps {
  initialSkills?: string[];
  onOpenModelSettings?: () => void;
}

interface AnswerDraft {
  selected: string[];
  text_answer: string;
  reported_invalid: boolean;
}

const QUESTION_TYPE_LABELS: Record<QuestionType, string> = {
  single_choice: "单选题",
  multi_choice: "多选题",
  true_false: "判断题",
  short_answer: "简答题",
};

const DIFFICULTY_LABELS: Record<string, string> = {
  junior: "初级",
  mid: "中级",
  senior: "高级",
};

const PRIORITY_META: Record<string, { label: string; badgeClass: string; order: number }> = {
  high: { label: "高优先级", badgeClass: "status-error", order: 1 },
  medium: { label: "中优先级", badgeClass: "badge-warn", order: 2 },
  low: { label: "低优先级", badgeClass: "status-muted", order: 3 },
};

const DEFAULT_TRUE_FALSE_OPTIONS = ["true. 正确", "false. 错误"];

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

function parseSkillsInput(raw: string): string[] {
  return raw
    .split(/[,，、;\n]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

function extractOptionValue(option: string, kind: QuestionType): string {
  const trimmed = option.trim();
  if (kind === "true_false") {
    const tfMatch = trimmed.match(/^(true|false)\b/i);
    if (tfMatch) {
      return tfMatch[1].toLowerCase();
    }
    if (trimmed === "正确" || trimmed === "对") {
      return "true";
    }
    if (trimmed === "错误" || trimmed === "错") {
      return "false";
    }
  }
  const prefixMatch = trimmed.match(/^([A-Za-z0-9]+)\s*[.、:：)\]]/);
  if (prefixMatch) {
    return prefixMatch[1];
  }
  return trimmed;
}

function buildInitialDrafts(questions: QuizQuestion[]): Record<string, AnswerDraft> {
  const drafts: Record<string, AnswerDraft> = {};
  for (const q of questions) {
    drafts[q.id] = {
      selected: [],
      text_answer: "",
      reported_invalid: false,
    };
  }
  return drafts;
}

function scoreColorVar(score: number): string {
  if (score >= 80) return "var(--success)";
  if (score >= 60) return "var(--warn)";
  return "var(--danger)";
}

function scoreBadgeClass(score: number): string {
  if (score >= 80) return "status-ok";
  if (score >= 60) return "badge-warn";
  return "status-error";
}

function scrollPageToTop() {
  if (typeof window !== "undefined" && typeof window.scrollTo === "function") {
    const doScroll = () => window.scrollTo({ top: 0, behavior: "smooth" });
    if (typeof window.requestAnimationFrame === "function") {
      window.requestAnimationFrame(() => {
        window.requestAnimationFrame(doScroll);
      });
    } else {
      doScroll();
    }
  }
}

export function SkillQuizPage({ initialSkills, onOpenModelSettings }: SkillQuizPageProps) {
  const initialSkillsKey = initialSkills?.join(",") ?? "";
  const [skillsInput, setSkillsInput] = useState(initialSkills?.join(", ") ?? "");
  const [difficulty, setDifficulty] = useState<string>("");
  const [questionCount, setQuestionCount] = useState<number>(8);

  const [quizzes, setQuizzes] = useState<QuizRecord[]>([]);
  const [attempts, setAttempts] = useState<QuizAttemptReport[]>([]);
  const [activeQuiz, setActiveQuiz] = useState<QuizRecord | null>(null);
  const [activeAttempt, setActiveAttempt] = useState<QuizAttemptReport | null>(null);
  const [drafts, setDrafts] = useState<Record<string, AnswerDraft>>({});

  const [loadingHistory, setLoadingHistory] = useState(true);
  const [generating, setGenerating] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<AppErrorPayload | null>(null);

  useEffect(() => {
    if (initialSkills && initialSkills.length > 0) {
      setSkillsInput(initialSkills.join(", "));
    }
  }, [initialSkills, initialSkillsKey]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const [loadedQuizzes, loadedAttempts] = await Promise.all([quizList(), quizAttempts()]);
        if (cancelled) return;
        setQuizzes(loadedQuizzes);
        setAttempts(loadedAttempts);
      } catch (err) {
        if (!cancelled) {
          setError(normalizeAppError(err));
        }
      } finally {
        if (!cancelled) {
          setLoadingHistory(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const quizTitleById = useMemo(() => {
    const map = new Map<string, QuizRecord>();
    for (const q of quizzes) {
      map.set(q.id, q);
    }
    if (activeQuiz) {
      map.set(activeQuiz.id, activeQuiz);
    }
    return map;
  }, [quizzes, activeQuiz]);

  const answeredCount = useMemo(() => {
    if (!activeQuiz) return 0;
    return activeQuiz.questions.filter((q) => {
      const draft = drafts[q.id];
      if (!draft) return false;
      if (draft.reported_invalid) return true;
      if (q.kind === "short_answer") {
        return draft.text_answer.trim().length > 0;
      }
      return draft.selected.length > 0;
    }).length;
  }, [activeQuiz, drafts]);

  const sortedPlan = useMemo(() => {
    if (!activeAttempt) return [];
    return [...activeAttempt.improvement_plan].sort((a, b) => {
      const pa = PRIORITY_META[a.priority]?.order ?? 9;
      const pb = PRIORITY_META[b.priority]?.order ?? 9;
      return pa - pb;
    });
  }, [activeAttempt]);

  const previousAttemptForActive = useMemo(() => {
    if (!activeAttempt) return null;
    const sameQuizAttempts = attempts
      .filter((a) => a.quiz_id === activeAttempt.quiz_id)
      .sort((a, b) => b.created_at - a.created_at);
    const idx = sameQuizAttempts.findIndex((a) => a.id === activeAttempt.id);
    if (idx >= 0 && idx + 1 < sameQuizAttempts.length) {
      return sameQuizAttempts[idx + 1];
    }
    return null;
  }, [activeAttempt, attempts]);

  const handleGenerate = async (e: FormEvent) => {
    e.preventDefault();
    setGenerating(true);
    setError(null);
    try {
      const skills = parseSkillsInput(skillsInput);
      const quiz = await quizGenerate({
        skills: skills.length > 0 ? skills : undefined,
        difficulty: difficulty || undefined,
        question_count: questionCount,
      });
      setQuizzes((prev) => [quiz, ...prev.filter((item) => item.id !== quiz.id)]);
      setActiveQuiz(quiz);
      setActiveAttempt(null);
      setDrafts(buildInitialDrafts(quiz.questions));
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setGenerating(false);
    }
  };

  const handleStartQuiz = (quiz: QuizRecord) => {
    setError(null);
    setActiveQuiz(quiz);
    setActiveAttempt(null);
    setDrafts(buildInitialDrafts(quiz.questions));
    scrollPageToTop();
  };

  const handleViewAttempt = (attempt: QuizAttemptReport) => {
    setError(null);
    setActiveAttempt(attempt);
    const matchedQuiz = quizTitleById.get(attempt.quiz_id) ?? null;
    if (matchedQuiz) {
      setActiveQuiz(matchedQuiz);
    }
    scrollPageToTop();
  };

  const updateDraft = (questionId: string, updater: (prev: AnswerDraft) => AnswerDraft) => {
    setDrafts((prev) => {
      const current = prev[questionId] ?? {
        selected: [],
        text_answer: "",
        reported_invalid: false,
      };
      return {
        ...prev,
        [questionId]: updater(current),
      };
    });
  };

  const handleToggleMultiChoice = (questionId: string, optionValue: string) => {
    updateDraft(questionId, (prev) => {
      const exists = prev.selected.includes(optionValue);
      return {
        ...prev,
        selected: exists
          ? prev.selected.filter((v) => v !== optionValue)
          : [...prev.selected, optionValue],
      };
    });
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!activeQuiz) return;

    setSubmitting(true);
    setError(null);
    try {
      const answers: UserAnswer[] = activeQuiz.questions.map((q) => {
        const draft = drafts[q.id] ?? {
          selected: [],
          text_answer: "",
          reported_invalid: false,
        };
        const trimmedText = draft.text_answer.trim();
        return {
          question_id: q.id,
          selected: q.kind === "short_answer" ? [] : draft.selected,
          text_answer:
            q.kind === "short_answer" ? (trimmedText.length > 0 ? trimmedText : null) : null,
          reported_invalid: draft.reported_invalid,
        };
      });

      const report = await quizSubmit({
        quiz_id: activeQuiz.id,
        answers,
      });
      setAttempts((prev) => [report, ...prev.filter((a) => a.id !== report.id)]);
      setActiveAttempt(report);
    } catch (err) {
      setError(normalizeAppError(err));
    } finally {
      setSubmitting(false);
    }
  };

  const renderError = () => {
    if (!error) return null;
    const isAiError = error.code.startsWith("ai.");
    const friendly = isAiError ? toFriendlyAiError(error) : null;

    return (
      <div className="result-card error" role="alert" style={{ marginBottom: "1rem" }}>
        <div>
          <strong>{friendly ? friendly.title : "测验请求失败"}</strong>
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

  const renderQuestionCard = (q: QuizQuestion, index: number) => {
    const draft = drafts[q.id] ?? {
      selected: [],
      text_answer: "",
      reported_invalid: false,
    };
    const displayOptions =
      q.kind === "true_false" && q.options.length === 0 ? DEFAULT_TRUE_FALSE_OPTIONS : q.options;

    return (
      <fieldset
        key={q.id}
        style={{
          border: `1px solid ${draft.reported_invalid ? "var(--warn)" : "var(--border)"}`,
          borderRadius: "10px",
          padding: "1rem",
          margin: 0,
          background: "var(--surface-subtle)",
          opacity: draft.reported_invalid ? 0.78 : 1,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: "0.5rem",
            flexWrap: "wrap",
            marginBottom: "0.5rem",
          }}
        >
          <div className="badges">
            <span className="badge badge-accent">第 {index + 1} 题</span>
            <span className="badge">{QUESTION_TYPE_LABELS[q.kind] ?? q.kind}</span>
            <span className="badge">{q.skill}</span>
            <span className="badge">{DIFFICULTY_LABELS[q.difficulty] ?? q.difficulty}</span>
          </div>

          <label
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: "0.35rem",
              fontSize: "0.84rem",
              color: draft.reported_invalid ? "var(--warn)" : "var(--muted)",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={draft.reported_invalid}
              onChange={(e) =>
                updateDraft(q.id, (prev) => ({ ...prev, reported_invalid: e.target.checked }))
              }
            />
            反馈题目有误（不计分）
          </label>
        </div>

        <legend
          style={{
            fontWeight: 600,
            fontSize: "0.96rem",
            marginBottom: "0.75rem",
            padding: 0,
            width: "100%",
          }}
        >
          {q.prompt}
        </legend>

        {q.kind === "single_choice" || q.kind === "true_false" ? (
          <div style={{ display: "flex", flexDirection: "column", gap: "0.45rem" }}>
            {displayOptions.map((opt) => {
              const value = extractOptionValue(opt, q.kind);
              const checked = draft.selected[0] === value;
              return (
                <label
                  key={opt}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "0.55rem",
                    padding: "0.45rem 0.65rem",
                    borderRadius: "8px",
                    border: `1px solid ${checked ? "var(--accent)" : "var(--border)"}`,
                    background: checked ? "var(--accent-bg)" : "var(--surface)",
                    cursor: "pointer",
                    fontSize: "0.92rem",
                  }}
                >
                  <input
                    type="radio"
                    name={`quiz-question-${q.id}`}
                    value={value}
                    checked={checked}
                    onChange={() => updateDraft(q.id, (prev) => ({ ...prev, selected: [value] }))}
                  />
                  <span>{opt}</span>
                </label>
              );
            })}
          </div>
        ) : q.kind === "multi_choice" ? (
          <div style={{ display: "flex", flexDirection: "column", gap: "0.45rem" }}>
            {displayOptions.map((opt) => {
              const value = extractOptionValue(opt, q.kind);
              const checked = draft.selected.includes(value);
              return (
                <label
                  key={opt}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "0.55rem",
                    padding: "0.45rem 0.65rem",
                    borderRadius: "8px",
                    border: `1px solid ${checked ? "var(--accent)" : "var(--border)"}`,
                    background: checked ? "var(--accent-bg)" : "var(--surface)",
                    cursor: "pointer",
                    fontSize: "0.92rem",
                  }}
                >
                  <input
                    type="checkbox"
                    value={value}
                    checked={checked}
                    onChange={() => handleToggleMultiChoice(q.id, value)}
                  />
                  <span>{opt}</span>
                </label>
              );
            })}
          </div>
        ) : (
          <div>
            <label
              htmlFor={`short-answer-${q.id}`}
              className="muted"
              style={{ display: "block", fontSize: "0.82rem", marginBottom: "0.35rem" }}
            >
              请写出你的核心思路与关键实践要点：
            </label>
            <textarea
              id={`short-answer-${q.id}`}
              aria-label={`${q.skill} 简答题作答`}
              className="text-input"
              rows={4}
              placeholder="在此输入你的解答..."
              value={draft.text_answer}
              onChange={(e) =>
                updateDraft(q.id, (prev) => ({ ...prev, text_answer: e.target.value }))
              }
              style={{ resize: "vertical", fontFamily: "inherit" }}
            />
          </div>
        )}
      </fieldset>
    );
  };

  return (
    <section className="skill-quiz-page" aria-label="能力测验">
      <header className="page-header">
        <div>
          <h2>技术能力测验与提升方案</h2>
          <p className="muted">
            根据简历或指定欠缺技能动态出题，结合客观题判分与简答题深度点评，生成分优先级提升路径
          </p>
        </div>
      </header>

      <form className="card" onSubmit={handleGenerate} style={{ marginBottom: "1rem" }}>
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "minmax(220px, 2fr) minmax(150px, 1fr) minmax(120px, 0.8fr) auto",
            gap: "0.75rem",
            alignItems: "end",
          }}
        >
          <div>
            <label htmlFor="quiz-skills-input" className="field-label" style={{ marginTop: 0 }}>
              技能范围（逗号分隔，留空自动使用简历技能）
            </label>
            <input
              id="quiz-skills-input"
              type="text"
              className="text-input"
              placeholder="如：Rust, Tokio, Kubernetes（留空自动读取简历）"
              value={skillsInput}
              onChange={(e) => setSkillsInput(e.target.value)}
            />
          </div>

          <div>
            <label
              htmlFor="quiz-difficulty-select"
              className="field-label"
              style={{ marginTop: 0 }}
            >
              难度级别
            </label>
            <select
              id="quiz-difficulty-select"
              className="text-input"
              value={difficulty}
              onChange={(e) => setDifficulty(e.target.value)}
            >
              <option value="">自动适配</option>
              <option value="junior">初级 (junior)</option>
              <option value="mid">中级 (mid)</option>
              <option value="senior">高级 (senior)</option>
            </select>
          </div>

          <div>
            <label htmlFor="quiz-count-select" className="field-label" style={{ marginTop: 0 }}>
              题量
            </label>
            <select
              id="quiz-count-select"
              className="text-input"
              value={questionCount}
              onChange={(e) => setQuestionCount(Number(e.target.value))}
            >
              <option value={5}>5 题</option>
              <option value={8}>8 题</option>
              <option value={12}>12 题</option>
            </select>
          </div>

          <button type="submit" className="btn btn-primary" disabled={generating}>
            {generating ? "正在出题..." : "生成测验题"}
          </button>
        </div>
      </form>

      {renderError()}

      {activeAttempt ? (
        <div
          style={{ display: "flex", flexDirection: "column", gap: "1rem", marginBottom: "1rem" }}
        >
          <article className="card" aria-label="测验结果总览">
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: "1rem",
                flexWrap: "wrap",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: "1rem", flexWrap: "wrap" }}>
                <div
                  style={{
                    minWidth: "92px",
                    padding: "0.75rem 1rem",
                    borderRadius: "12px",
                    background: "var(--surface-subtle)",
                    border: `2px solid ${scoreColorVar(activeAttempt.total_score)}`,
                    textAlign: "center",
                  }}
                >
                  <div
                    style={{
                      fontSize: "1.9rem",
                      fontWeight: 700,
                      lineHeight: 1.1,
                      color: scoreColorVar(activeAttempt.total_score),
                    }}
                  >
                    {activeAttempt.total_score}
                  </div>
                  <div className="muted" style={{ fontSize: "0.78rem" }}>
                    总分 / 100
                  </div>
                </div>

                <div>
                  <div className="config-title-row">
                    <h3 style={{ margin: 0 }}>
                      {quizTitleById.get(activeAttempt.quiz_id)?.title ?? "能力测验报告"}
                    </h3>
                    {previousAttemptForActive && (
                      <span
                        className={`badge ${
                          activeAttempt.total_score >= previousAttemptForActive.total_score
                            ? "status-ok"
                            : "badge-warn"
                        }`}
                      >
                        {activeAttempt.total_score > previousAttemptForActive.total_score
                          ? `较上次 +${activeAttempt.total_score - previousAttemptForActive.total_score} 分`
                          : activeAttempt.total_score < previousAttemptForActive.total_score
                            ? `较上次 ${activeAttempt.total_score - previousAttemptForActive.total_score} 分`
                            : "与上次持平"}
                      </span>
                    )}
                  </div>
                  <p style={{ margin: "0.4rem 0 0", fontSize: "0.93rem" }}>
                    {activeAttempt.summary}
                  </p>
                  <div className="config-meta">
                    <span>作答时间：{formatTime(activeAttempt.created_at)}</span>
                    <span>总题数：{activeAttempt.graded_questions.length} 题</span>
                  </div>
                </div>
              </div>

              {quizTitleById.get(activeAttempt.quiz_id) && (
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => handleStartQuiz(quizTitleById.get(activeAttempt.quiz_id)!)}
                >
                  再次复测
                </button>
              )}
            </div>
          </article>

          <article className="card" aria-label="各技能掌握度">
            <h3 style={{ margin: "0 0 0.85rem" }}>各技能掌握度与简历偏差</h3>
            {activeAttempt.skill_mastery.length === 0 ? (
              <p className="muted" style={{ margin: 0 }}>
                暂无技能掌握度数据。
              </p>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: "0.85rem" }}>
                {activeAttempt.skill_mastery.map((item) => {
                  const pct = clampPercent(item.mastery_percent);
                  return (
                    <div
                      key={item.skill}
                      style={{
                        border: "1px solid var(--border)",
                        borderRadius: "10px",
                        padding: "0.75rem 0.9rem",
                        background: "var(--surface-subtle)",
                      }}
                    >
                      <div
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          marginBottom: "0.35rem",
                        }}
                      >
                        <strong>{item.skill}</strong>
                        <strong style={{ color: scoreColorVar(pct) }}>{pct}%</strong>
                      </div>
                      <div
                        role="progressbar"
                        aria-label={`${item.skill} 掌握度`}
                        aria-valuenow={pct}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        style={{
                          height: "8px",
                          borderRadius: "999px",
                          background: "var(--border)",
                          overflow: "hidden",
                          marginBottom: "0.45rem",
                        }}
                      >
                        <div
                          style={{
                            width: `${pct}%`,
                            height: "100%",
                            background: scoreColorVar(pct),
                            borderRadius: "999px",
                          }}
                        />
                      </div>
                      <p className="muted" style={{ margin: 0, fontSize: "0.86rem" }}>
                        {item.gap_note}
                      </p>
                    </div>
                  );
                })}
              </div>
            )}
          </article>

          <article className="card" aria-label="针对性提升方案">
            <h3 style={{ margin: "0 0 0.85rem" }}>针对性提升方案</h3>
            {sortedPlan.length === 0 ? (
              <p className="muted" style={{ margin: 0 }}>
                当前表现优秀，暂无必须立即补齐的短板项。
              </p>
            ) : (
              <ul className="config-list">
                {sortedPlan.map((step, idx) => {
                  const pMeta = PRIORITY_META[step.priority] ?? {
                    label: step.priority,
                    badgeClass: "status-muted",
                    order: 9,
                  };
                  return (
                    <li
                      key={`${step.topic}-${idx}`}
                      style={{
                        border: "1px solid var(--border)",
                        borderRadius: "10px",
                        padding: "0.85rem 1rem",
                        background: "var(--surface-subtle)",
                        display: "flex",
                        flexDirection: "column",
                        gap: "0.45rem",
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
                        <div className="config-title-row">
                          <span className={`badge ${pMeta.badgeClass}`}>{pMeta.label}</span>
                          <strong>{step.topic}</strong>
                        </div>
                        <span className="badge badge-accent">预计 {step.estimated_hours} 小时</span>
                      </div>

                      <p style={{ margin: 0, fontSize: "0.9rem" }}>{step.learning_path}</p>

                      {step.resource_types.length > 0 && (
                        <div className="badges">
                          <span className="muted" style={{ fontSize: "0.8rem" }}>
                            推荐资源：
                          </span>
                          {step.resource_types.map((res) => (
                            <span key={res} className="badge">
                              {res}
                            </span>
                          ))}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </article>

          <article className="card" aria-label="逐题批改详情">
            <h3 style={{ margin: "0 0 0.85rem" }}>逐题批改详情</h3>
            <ul className="config-list">
              {activeAttempt.graded_questions.map((g, idx) => {
                const quizObj = quizTitleById.get(activeAttempt.quiz_id);
                const questionObj = quizObj?.questions.find((q) => q.id === g.question_id);
                return (
                  <li
                    key={g.question_id}
                    style={{
                      border: "1px solid var(--border)",
                      borderRadius: "10px",
                      padding: "0.85rem 1rem",
                      background: "var(--surface-subtle)",
                      display: "flex",
                      flexDirection: "column",
                      gap: "0.4rem",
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
                        <span className="badge badge-accent">第 {idx + 1} 题</span>
                        <span className="badge">{g.skill}</span>
                        {g.excluded_as_invalid ? (
                          <span className="badge badge-warn">已排除不计分</span>
                        ) : (
                          <span className={`badge ${g.is_correct ? "status-ok" : "status-error"}`}>
                            {g.is_correct ? "通过" : "待加强"}
                          </span>
                        )}
                      </div>
                      <strong style={{ fontSize: "0.9rem" }}>
                        {g.excluded_as_invalid ? "不计分" : `${g.score} / ${g.max_score} 分`}
                      </strong>
                    </div>

                    {questionObj && (
                      <div style={{ fontWeight: 500, fontSize: "0.92rem" }}>
                        {questionObj.prompt}
                      </div>
                    )}

                    <p style={{ margin: 0, fontSize: "0.88rem" }}>
                      <strong>批改反馈：</strong>
                      {g.feedback}
                    </p>
                    <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                      <strong>参考解析：</strong>
                      {g.reference_answer}
                    </p>
                  </li>
                );
              })}
            </ul>
          </article>
        </div>
      ) : activeQuiz ? (
        <form
          className="card"
          onSubmit={handleSubmit}
          aria-label="测验作答区"
          style={{ marginBottom: "1rem" }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "flex-start",
              justifyContent: "space-between",
              gap: "0.75rem",
              flexWrap: "wrap",
              marginBottom: "1rem",
            }}
          >
            <div>
              <h3 style={{ margin: "0 0 0.25rem" }}>{activeQuiz.title}</h3>
              <div className="config-meta">
                <span>
                  难度：{DIFFICULTY_LABELS[activeQuiz.difficulty] ?? activeQuiz.difficulty}
                </span>
                <span>考察技能：{activeQuiz.skills.join("、")}</span>
                <span>
                  模型：<code>{activeQuiz.model_id}</code>
                </span>
              </div>
            </div>
            <span className="badge badge-accent">
              已作答 {answeredCount} / {activeQuiz.questions.length} 题
            </span>
          </div>

          <div style={{ display: "flex", flexDirection: "column", gap: "0.9rem" }}>
            {activeQuiz.questions.map((q, idx) => renderQuestionCard(q, idx))}
          </div>

          <div
            style={{
              marginTop: "1.1rem",
              paddingTop: "0.9rem",
              borderTop: "1px solid var(--border)",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "0.75rem",
              flexWrap: "wrap",
            }}
          >
            <span className="muted" style={{ fontSize: "0.85rem" }}>
              提交后系统将对客观题立即判分，并调用 AI 对简答题点评与生成提升计划
            </span>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? "正在批改并生成方案..." : "提交并生成提升方案"}
            </button>
          </div>
        </form>
      ) : null}

      <div
        style={{
          display: "grid",
          gridTemplateColumns: "repeat(auto-fit, minmax(300px, 1fr))",
          gap: "1rem",
        }}
      >
        <section className="card" aria-label="历史测验列表">
          <h3 style={{ margin: "0 0 0.75rem", fontSize: "1rem" }}>历史测验（{quizzes.length}）</h3>
          {loadingHistory ? (
            <p className="muted">正在加载历史测验...</p>
          ) : quizzes.length === 0 ? (
            <p className="muted" style={{ margin: 0 }}>
              还没有历史测验，点击上方「生成测验题」开始第一次摸底吧。
            </p>
          ) : (
            <ul className="config-list">
              {quizzes.map((q) => {
                const quizAttemptsList = attempts
                  .filter((a) => a.quiz_id === q.id)
                  .sort((a, b) => b.created_at - a.created_at);
                const latestAttempt = quizAttemptsList[0] ?? null;
                return (
                  <li
                    key={q.id}
                    style={{
                      border: "1px solid var(--border)",
                      borderRadius: "10px",
                      padding: "0.75rem",
                      background: "var(--surface-subtle)",
                      display: "flex",
                      flexDirection: "column",
                      gap: "0.45rem",
                    }}
                  >
                    <div className="config-title-row">
                      <strong>{q.title}</strong>
                      <span className="badge">
                        {DIFFICULTY_LABELS[q.difficulty] ?? q.difficulty}
                      </span>
                      <span className="badge">{q.questions.length} 题</span>
                      {latestAttempt && (
                        <span className={`badge ${scoreBadgeClass(latestAttempt.total_score)}`}>
                          最近 {latestAttempt.total_score} 分
                        </span>
                      )}
                    </div>
                    <div className="muted" style={{ fontSize: "0.8rem" }}>
                      技能：{q.skills.join("、")} · {formatTime(q.created_at)}
                    </div>
                    <div className="config-actions">
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => handleStartQuiz(q)}
                      >
                        {latestAttempt ? "重新复测" : "开始作答"}
                      </button>
                      {latestAttempt && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => handleViewAttempt(latestAttempt)}
                        >
                          查看最新报告
                        </button>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <section className="card" aria-label="作答记录与复测对比">
          <h3 style={{ margin: "0 0 0.75rem", fontSize: "1rem" }}>
            作答记录与复测进步对比（{attempts.length}）
          </h3>
          {loadingHistory ? (
            <p className="muted">正在加载作答记录...</p>
          ) : attempts.length === 0 ? (
            <p className="muted" style={{ margin: 0 }}>
              提交测验后会在这里记录每次成绩，支持同一套题或多次复测的进步对比。
            </p>
          ) : (
            <ul className="config-list">
              {attempts.map((attempt, index) => {
                const prevSameQuiz = attempts
                  .slice(index + 1)
                  .find((older) => older.quiz_id === attempt.quiz_id);
                const prevAny = attempts[index + 1] ?? null;
                const baseline = prevSameQuiz ?? prevAny;
                const delta = baseline ? attempt.total_score - baseline.total_score : null;
                const quizTitle = quizTitleById.get(attempt.quiz_id)?.title ?? "能力测验";
                const isSelected = activeAttempt?.id === attempt.id;

                return (
                  <li
                    key={attempt.id}
                    style={{
                      border: `1px solid ${isSelected ? "var(--accent)" : "var(--border)"}`,
                      borderRadius: "10px",
                      padding: "0.75rem",
                      background: isSelected ? "var(--accent-bg)" : "var(--surface-subtle)",
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: "0.5rem",
                      flexWrap: "wrap",
                    }}
                  >
                    <div>
                      <div className="config-title-row">
                        <strong>{quizTitle}</strong>
                        <span className={`badge ${scoreBadgeClass(attempt.total_score)}`}>
                          {attempt.total_score} 分
                        </span>
                        {delta !== null && (
                          <span
                            className={`badge ${
                              delta > 0 ? "status-ok" : delta < 0 ? "status-error" : "status-muted"
                            }`}
                          >
                            {delta > 0 ? `进步 +${delta} 分` : delta < 0 ? `${delta} 分` : "持平"}
                          </span>
                        )}
                      </div>
                      <div className="muted" style={{ fontSize: "0.8rem", marginTop: "0.2rem" }}>
                        {formatTime(attempt.created_at)}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm"
                      onClick={() => handleViewAttempt(attempt)}
                    >
                      查看报告
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      </div>
    </section>
  );
}
