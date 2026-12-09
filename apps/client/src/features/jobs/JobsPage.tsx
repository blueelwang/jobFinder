import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  jobMark,
  jobsImportManual,
  jobsListCached,
  jobsSearch,
  normalizeAppError,
  profileGet,
  sourceList,
  sourceLogin,
  sourceSession,
  type AppErrorPayload,
  type Education,
  type JobListFilter,
  type JobMarkKind,
  type MatchBreakdown,
  type ScoredJob,
  type SessionStatus,
  type SourceDescriptor,
} from "../../lib/api";
import {
  JobDetailPanel,
  formatEducation,
  formatExperience,
  formatSalary,
  formatSourceName,
} from "./JobDetailPanel";

export interface JobsPageProps {
  onOpenModelSettings?: () => void;
  onGoProfile?: () => void;
}

const DEFAULT_SOURCES: SourceDescriptor[] = [
  {
    id: "boss",
    name: "BOSS 直聘",
    login_url: "https://www.zhipin.com/web/user/",
    enabled_in_mvp: true,
  },
  {
    id: "chinahr",
    name: "中华英才网",
    login_url: "https://www.chinahr.com/",
    enabled_in_mvp: true,
  },
];

const BREAKDOWN_DIMENSIONS: Array<{
  key: keyof MatchBreakdown;
  label: string;
  weight: string;
}> = [
  { key: "skills", label: "技能", weight: "35%" },
  { key: "keywords", label: "关键词", weight: "20%" },
  { key: "city", label: "城市", weight: "15%" },
  { key: "salary", label: "薪资", weight: "15%" },
  { key: "experience", label: "经验", weight: "10%" },
  { key: "education", label: "学历", weight: "5%" },
];

function toFriendlySourceError(err: AppErrorPayload): string {
  switch (err.code) {
    case "source.needs_user_action":
      return "招聘平台触发了安全验证，请在弹出的窗口中由本人完成验证后重试（JobFinder 不会自动绕过验证码或风控）。";
    case "source.not_logged_in":
      return "尚未登录该招聘平台，请先点击「登录平台账号」在弹出窗口中完成本人登录后再拉取职位。";
    case "source.throttled":
      return "当前平台拉取过于频繁，已触发本地频率保护，请稍等片刻再试以保护你的账号安全。";
    case "source.parse_error":
      return `平台页面结构暂未识别（${err.message}），可稍后重试或使用下方「手动添加 JD」。`;
    case "source.browser_error":
      return `平台浏览器窗口异常（${err.message}），请重试或使用下方「手动添加 JD」。`;
    default:
      return err.message || "操作失败，请稍后重试。";
  }
}

function parseSalaryInput(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const num = Number(trimmed);
  if (!Number.isFinite(num) || num <= 0) return undefined;
  // 输入 25 视为 25K（25000 元），输入 25000 直接视为元
  return num < 1000 ? Math.round(num * 1000) : Math.round(num);
}

function scoreBadgeClass(score: number): string {
  if (score >= 75) return "status-ok";
  if (score >= 50) return "badge-accent";
  return "status-muted";
}

function breakdownTooltip(b: MatchBreakdown): string {
  return BREAKDOWN_DIMENSIONS.map((dim) => `${dim.label} ${Math.round(b[dim.key] * 100)}%`).join(
    " · ",
  );
}

export function JobsPage({ onOpenModelSettings, onGoProfile }: JobsPageProps) {
  // 平台连接状态
  const [sources, setSources] = useState<SourceDescriptor[]>(DEFAULT_SOURCES);
  const [selectedSourceId, setSelectedSourceId] = useState<string>("boss");
  const [sessionMap, setSessionMap] = useState<Record<string, SessionStatus | undefined>>({});
  const [loggingIn, setLoggingIn] = useState(false);
  const [sourceFeedback, setSourceFeedback] = useState<{
    type: "ok" | "error";
    text: string;
  } | null>(null);

  // 简历提醒
  const [hasResume, setHasResume] = useState<boolean>(true);

  // 在线拉取状态
  const [searchKeyword, setSearchKeyword] = useState("");
  const [searchCity, setSearchCity] = useState("");
  const [searching, setSearching] = useState(false);
  const [currentPage, setCurrentPage] = useState(1);
  const [hasMoreRemote, setHasMoreRemote] = useState(false);
  const [searchMessage, setSearchMessage] = useState<{
    type: "ok" | "error";
    text: string;
  } | null>(null);

  // 手动添加 JD 折叠区状态
  const [manualOpen, setManualOpen] = useState(false);
  const [manualTitle, setManualTitle] = useState("");
  const [manualCompany, setManualCompany] = useState("");
  const [manualCity, setManualCity] = useState("");
  const [manualDistrict, setManualDistrict] = useState("");
  const [manualSalaryMin, setManualSalaryMin] = useState("");
  const [manualSalaryMax, setManualSalaryMax] = useState("");
  const [manualSalaryMonths, setManualSalaryMonths] = useState("12");
  const [manualMinYears, setManualMinYears] = useState("");
  const [manualEducation, setManualEducation] = useState<Education>("Bachelor");
  const [manualSkills, setManualSkills] = useState("");
  const [manualUrl, setManualUrl] = useState("");
  const [manualDescription, setManualDescription] = useState("");
  const [importingManual, setImportingManual] = useState(false);
  const [manualFeedback, setManualFeedback] = useState<{
    type: "ok" | "error";
    text: string;
  } | null>(null);

  // 本地筛选与排序状态
  const [filterSource, setFilterSource] = useState<string>("all");
  const [filterKeyword, setFilterKeyword] = useState("");
  const [sortBy, setSortBy] = useState<"score" | "salary" | "latest">("score");
  const [onlyFavorites, setOnlyFavorites] = useState(false);
  const [includeNotInterested, setIncludeNotInterested] = useState(false);

  // 职位列表与详情面板状态
  const [jobs, setJobs] = useState<ScoredJob[]>([]);
  const [loadingJobs, setLoadingJobs] = useState(true);
  const [listError, setListError] = useState<string | null>(null);
  const [expandedScoreIds, setExpandedScoreIds] = useState<Record<string, boolean>>({});
  const [markingJobId, setMarkingJobId] = useState<string | null>(null);
  const [selectedJob, setSelectedJob] = useState<ScoredJob | null>(null);

  const buildFilter = useCallback((): JobListFilter => {
    return {
      source_id: filterSource === "all" ? null : filterSource,
      keyword: filterKeyword.trim() || null,
      sort_by: sortBy,
      only_favorites: onlyFavorites,
      include_not_interested: includeNotInterested,
    };
  }, [filterSource, filterKeyword, sortBy, onlyFavorites, includeNotInterested]);

  const loadCachedJobs = useCallback(
    async (filterOverride?: JobListFilter) => {
      setLoadingJobs(true);
      setListError(null);
      try {
        const list = await jobsListCached(filterOverride ?? buildFilter());
        setJobs(list);
      } catch (err) {
        setListError(normalizeAppError(err).message);
      } finally {
        setLoadingJobs(false);
      }
    },
    [buildFilter],
  );

  // 初始化：加载平台列表与用户求职偏好
  useEffect(() => {
    let cancelled = false;

    sourceList()
      .then((list) => {
        if (cancelled || !Array.isArray(list) || list.length === 0) return;
        setSources(list);
        const firstEnabled = list.find((s) => s.enabled_in_mvp) ?? list[0];
        if (firstEnabled) {
          setSelectedSourceId(firstEnabled.id);
        }
        for (const src of list) {
          sourceSession(src.id)
            .then((status) => {
              if (!cancelled && (status === "LoggedIn" || status === "LoggedOut")) {
                setSessionMap((prev) => ({ ...prev, [src.id]: status }));
              }
            })
            .catch(() => {
              // 忽略会话探测异常
            });
        }
      })
      .catch(() => {
        // 保留默认平台列表
      });

    profileGet()
      .then((profile) => {
        if (cancelled || !profile) return;
        setHasResume(Boolean(profile.current_resume));
        const defaultKw = profile.preferences?.keywords?.[0] ?? "";
        const defaultCity = profile.preferences?.cities?.[0] ?? "";
        if (defaultKw) {
          setSearchKeyword((prev) => (prev ? prev : defaultKw));
        }
        if (defaultCity) {
          setSearchCity((prev) => (prev ? prev : defaultCity));
        }
      })
      .catch(() => {
        // 忽略偏好加载异常
      });

    return () => {
      cancelled = true;
    };
  }, []);

  // 当筛选或排序变化时离线刷新本地职位缓存
  useEffect(() => {
    let cancelled = false;
    setLoadingJobs(true);
    setListError(null);

    jobsListCached(buildFilter())
      .then((list) => {
        if (!cancelled) {
          setJobs(Array.isArray(list) ? list : []);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setListError(normalizeAppError(err).message);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setLoadingJobs(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [buildFilter]);

  const activeSource =
    sources.find((s) => s.id === selectedSourceId) ?? sources[0] ?? DEFAULT_SOURCES[0];

  const handleLogin = async () => {
    setLoggingIn(true);
    setSourceFeedback(null);
    try {
      await sourceLogin(activeSource.id);
      setSessionMap((prev) => ({ ...prev, [activeSource.id]: "LoggedIn" }));
      setSourceFeedback({
        type: "ok",
        text: `已打开 ${activeSource.name} 登录窗口，登录完成后即可拉取职位。`,
      });
    } catch (err) {
      setSourceFeedback({
        type: "error",
        text: toFriendlySourceError(normalizeAppError(err)),
      });
    } finally {
      setLoggingIn(false);
    }
  };

  const runRemoteSearch = async (targetPage: number) => {
    const kw = searchKeyword.trim();
    if (!kw) {
      setSearchMessage({
        type: "error",
        text: "请先输入搜索关键词（例如 Rust、Go、前端、Java）。",
      });
      return;
    }

    setSearching(true);
    setSearchMessage(null);
    try {
      const res = await jobsSearch({
        source_id: activeSource.id,
        keyword: kw,
        city: searchCity.trim() || undefined,
        page: targetPage,
      });
      setCurrentPage(targetPage);
      setHasMoreRemote(res.has_more);
      setSearchMessage({
        type: "ok",
        text: `已从 ${activeSource.name} 第 ${targetPage} 页拉取 ${res.fetched_count} 条技术岗位并合并到本地列表${res.has_more ? "。" : "（已无更多结果）。"}`,
      });
      await loadCachedJobs();
    } catch (err) {
      setSearchMessage({
        type: "error",
        text: toFriendlySourceError(normalizeAppError(err)),
      });
    } finally {
      setSearching(false);
    }
  };

  const handleSearch = async (e: FormEvent) => {
    e.preventDefault();
    await runRemoteSearch(1);
  };

  const handleManualImport = async (e: FormEvent) => {
    e.preventDefault();
    setManualFeedback(null);

    if (!manualTitle.trim() || !manualCompany.trim() || !manualCity.trim()) {
      setManualFeedback({
        type: "error",
        text: "请填写职位名、公司名和城市。",
      });
      return;
    }

    const skillsList = manualSkills
      .split(/[,，、;\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);

    const parsedMin = parseSalaryInput(manualSalaryMin);
    const parsedMax = parseSalaryInput(manualSalaryMax);
    const parsedMonths = Number(manualSalaryMonths);
    const parsedYears = manualMinYears.trim() ? Number(manualMinYears) : undefined;

    setImportingManual(true);
    try {
      const created = await jobsImportManual({
        title: manualTitle.trim(),
        company: manualCompany.trim(),
        city: manualCity.trim(),
        district: manualDistrict.trim() || undefined,
        salary_min: parsedMin,
        salary_max: parsedMax,
        salary_months:
          Number.isFinite(parsedMonths) && parsedMonths >= 12 ? Math.round(parsedMonths) : 12,
        min_years:
          parsedYears !== undefined && Number.isFinite(parsedYears) && parsedYears >= 0
            ? Math.round(parsedYears)
            : undefined,
        education: manualEducation,
        skills: skillsList,
        description: manualDescription.trim(),
        url: manualUrl.trim() || undefined,
      });

      setJobs((prev) => [created, ...prev.filter((item) => item.stored.id !== created.stored.id)]);
      setManualTitle("");
      setManualCompany("");
      setManualCity(searchCity || "");
      setManualDistrict("");
      setManualSalaryMin("");
      setManualSalaryMax("");
      setManualSalaryMonths("12");
      setManualMinYears("");
      setManualSkills("");
      setManualUrl("");
      setManualDescription("");
      setManualFeedback({
        type: "ok",
        text: created.score
          ? `已导入「${created.stored.job.title}」，当前规则匹配分 ${created.score.total} 分。`
          : `已导入「${created.stored.job.title}」（上传简历后可自动计算匹配分）。`,
      });
    } catch (err) {
      setManualFeedback({
        type: "error",
        text: normalizeAppError(err).message,
      });
    } finally {
      setImportingManual(false);
    }
  };

  const handleMarkChange = async (jobId: string, nextKind: JobMarkKind | null) => {
    setMarkingJobId(jobId);
    try {
      const marks = await jobMark({ job_id: jobId, kind: nextKind });
      const returnedMark = Array.isArray(marks)
        ? (marks.find((m) => m.job_id === jobId) ?? null)
        : null;
      const updatedMark =
        nextKind === null
          ? null
          : (returnedMark ?? {
              job_id: jobId,
              kind: nextKind,
              reason: null,
              updated_at: Math.floor(Date.now() / 1000),
            });

      setJobs((prev) => {
        const nextList = prev.map((item) =>
          item.stored.id === jobId ? { ...item, mark: updatedMark } : item,
        );
        return nextList.filter((item) => {
          if (onlyFavorites && item.mark?.kind !== "favorite") return false;
          if (!includeNotInterested && item.mark?.kind === "not_interested") return false;
          return true;
        });
      });

      setSelectedJob((prev) =>
        prev && prev.stored.id === jobId ? { ...prev, mark: updatedMark } : prev,
      );
    } catch (err) {
      setListError(normalizeAppError(err).message);
    } finally {
      setMarkingJobId(null);
    }
  };

  const toggleBreakdown = (jobId: string) => {
    setExpandedScoreIds((prev) => ({ ...prev, [jobId]: !prev[jobId] }));
  };

  const handleJobUpdated = (updated: ScoredJob) => {
    setJobs((prev) => prev.map((item) => (item.stored.id === updated.stored.id ? updated : item)));
    setSelectedJob(updated);
  };

  // 如果打开了职位详情面板，展示完整详情与 AI 匹配度分析
  if (selectedJob) {
    const liveSelected = jobs.find((j) => j.stored.id === selectedJob.stored.id) ?? selectedJob;
    return (
      <JobDetailPanel
        scoredJob={liveSelected}
        onClose={() => setSelectedJob(null)}
        onJobUpdated={handleJobUpdated}
        onMarkChange={handleMarkChange}
        onOpenModelSettings={onOpenModelSettings}
        onGoProfile={onGoProfile}
      />
    );
  }

  return (
    <section className="jobs-page" aria-label="职位列表">
      <header className="page-header">
        <div>
          <h2>职位发现与匹配</h2>
          <p className="muted">
            连接招聘平台或粘贴技术岗 JD，按简历与求职偏好自动计算 6 维度匹配分，并支持 AI 深度分析
          </p>
        </div>
        {onGoProfile && (
          <button type="button" className="btn btn-secondary btn-sm" onClick={onGoProfile}>
            简历与偏好设置
          </button>
        )}
      </header>

      {!hasResume && (
        <div className="setup-banner" role="status">
          <span>尚未导入个人简历，导入后可获得更准确的技能命中高亮与 AI 岗位匹配分析。</span>
          {onGoProfile && (
            <button type="button" className="btn btn-primary btn-sm" onClick={onGoProfile}>
              去导入简历
            </button>
          )}
        </div>
      )}

      {/* 1. 平台连接栏 + 在线拉取栏 */}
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
          <div style={{ display: "flex", alignItems: "center", gap: "0.5rem", flexWrap: "wrap" }}>
            <strong style={{ fontSize: "0.95rem" }}>招聘平台：</strong>
            {sources.map((src) => {
              const isSelected = src.id === activeSource.id;
              const status = sessionMap[src.id];
              return (
                <button
                  key={src.id}
                  type="button"
                  className={`btn btn-sm ${isSelected ? "btn-primary" : "btn-secondary"}`}
                  aria-pressed={isSelected}
                  onClick={() => {
                    setSelectedSourceId(src.id);
                    setSourceFeedback(null);
                  }}
                >
                  {src.name}
                  {status === "LoggedIn" ? " · 已登录" : ""}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={loggingIn}
            onClick={handleLogin}
          >
            {loggingIn ? "正在打开登录窗口..." : "登录平台账号"}
          </button>
        </div>

        <p className="muted" style={{ margin: "0 0 0.85rem", fontSize: "0.82rem" }}>
          🔒 安全提示：点击「登录平台账号」后将在弹出窗口中由本人登录，JobFinder
          不保存密码、不绕过验证码或风控。
        </p>

        {sourceFeedback && (
          <p
            className={sourceFeedback.type === "ok" ? "inline-ok" : "inline-err"}
            role={sourceFeedback.type === "ok" ? "status" : "alert"}
            style={{ marginBottom: "0.75rem" }}
          >
            {sourceFeedback.type === "ok" ? "✅ " : "❌ "}
            {sourceFeedback.text}
          </p>
        )}

        {/* 在线拉取表单 */}
        <form
          onSubmit={handleSearch}
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "0.6rem",
            alignItems: "flex-end",
          }}
        >
          <div style={{ flex: "2 1 200px" }}>
            <label className="field-label" htmlFor="job-search-keyword" style={{ marginTop: 0 }}>
              搜索关键词
            </label>
            <input
              id="job-search-keyword"
              type="text"
              className="text-input"
              placeholder="如：Rust、前端、Go、Java"
              value={searchKeyword}
              onChange={(e) => setSearchKeyword(e.target.value)}
            />
          </div>
          <div style={{ flex: "1 1 130px" }}>
            <label className="field-label" htmlFor="job-search-city" style={{ marginTop: 0 }}>
              目标城市
            </label>
            <input
              id="job-search-city"
              type="text"
              className="text-input"
              placeholder="如：杭州、北京、上海"
              value={searchCity}
              onChange={(e) => setSearchCity(e.target.value)}
            />
          </div>
          <button type="submit" className="btn btn-primary" disabled={searching}>
            {searching ? "拉取中..." : "从平台拉取职位"}
          </button>
        </form>

        {searchMessage && (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "0.75rem",
              flexWrap: "wrap",
              marginTop: "0.65rem",
            }}
          >
            <p
              className={searchMessage.type === "ok" ? "inline-ok" : "inline-err"}
              role={searchMessage.type === "ok" ? "status" : "alert"}
              style={{ margin: 0 }}
            >
              {searchMessage.type === "ok" ? "✅ " : "❌ "}
              {searchMessage.text}
            </p>
            {searchMessage.type === "ok" && hasMoreRemote && (
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={searching}
                onClick={() => void runRemoteSearch(currentPage + 1)}
              >
                {searching ? "拉取中..." : `继续拉取第 ${currentPage + 1} 页`}
              </button>
            )}
          </div>
        )}

        {/* 手动添加 JD 折叠区 */}
        <div className="advanced-box">
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            aria-expanded={manualOpen}
            onClick={() => {
              setManualOpen((open) => !open);
              setManualFeedback(null);
            }}
          >
            {manualOpen ? "▾ 收起手动添加 JD" : "▸ 手动添加 JD（离线粘贴任意技术岗位）"}
          </button>

          {manualOpen && (
            <form
              onSubmit={handleManualImport}
              className="advanced-content"
              style={{ display: "flex", flexDirection: "column", gap: "0.65rem" }}
            >
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
                  gap: "0.6rem",
                }}
              >
                <div>
                  <label className="field-label" htmlFor="manual-title" style={{ marginTop: 0 }}>
                    职位名 *
                  </label>
                  <input
                    id="manual-title"
                    type="text"
                    className="text-input"
                    placeholder="如：资深 Rust 后端工程师"
                    value={manualTitle}
                    onChange={(e) => setManualTitle(e.target.value)}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor="manual-company" style={{ marginTop: 0 }}>
                    公司 *
                  </label>
                  <input
                    id="manual-company"
                    type="text"
                    className="text-input"
                    placeholder="如：星辰科技"
                    value={manualCompany}
                    onChange={(e) => setManualCompany(e.target.value)}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor="manual-city" style={{ marginTop: 0 }}>
                    城市 *
                  </label>
                  <input
                    id="manual-city"
                    type="text"
                    className="text-input"
                    placeholder="如：杭州"
                    value={manualCity}
                    onChange={(e) => setManualCity(e.target.value)}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor="manual-district" style={{ marginTop: 0 }}>
                    区域
                  </label>
                  <input
                    id="manual-district"
                    type="text"
                    className="text-input"
                    placeholder="如：余杭区"
                    value={manualDistrict}
                    onChange={(e) => setManualDistrict(e.target.value)}
                  />
                </div>
              </div>

              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(130px, 1fr))",
                  gap: "0.6rem",
                }}
              >
                <div>
                  <label
                    className="field-label"
                    htmlFor="manual-salary-min"
                    style={{ marginTop: 0 }}
                  >
                    月薪下限（K）
                  </label>
                  <input
                    id="manual-salary-min"
                    type="number"
                    min={0}
                    className="text-input"
                    placeholder="如：25"
                    value={manualSalaryMin}
                    onChange={(e) => setManualSalaryMin(e.target.value)}
                  />
                </div>
                <div>
                  <label
                    className="field-label"
                    htmlFor="manual-salary-max"
                    style={{ marginTop: 0 }}
                  >
                    月薪上限（K）
                  </label>
                  <input
                    id="manual-salary-max"
                    type="number"
                    min={0}
                    className="text-input"
                    placeholder="如：40"
                    value={manualSalaryMax}
                    onChange={(e) => setManualSalaryMax(e.target.value)}
                  />
                </div>
                <div>
                  <label
                    className="field-label"
                    htmlFor="manual-salary-months"
                    style={{ marginTop: 0 }}
                  >
                    薪资月数
                  </label>
                  <input
                    id="manual-salary-months"
                    type="number"
                    min={12}
                    max={24}
                    className="text-input"
                    value={manualSalaryMonths}
                    onChange={(e) => setManualSalaryMonths(e.target.value)}
                  />
                </div>
                <div>
                  <label
                    className="field-label"
                    htmlFor="manual-min-years"
                    style={{ marginTop: 0 }}
                  >
                    最低经验（年）
                  </label>
                  <input
                    id="manual-min-years"
                    type="number"
                    min={0}
                    className="text-input"
                    placeholder="如：3"
                    value={manualMinYears}
                    onChange={(e) => setManualMinYears(e.target.value)}
                  />
                </div>
                <div>
                  <label
                    className="field-label"
                    htmlFor="manual-education"
                    style={{ marginTop: 0 }}
                  >
                    学历要求
                  </label>
                  <select
                    id="manual-education"
                    className="text-input"
                    value={manualEducation}
                    onChange={(e) => setManualEducation(e.target.value as Education)}
                  >
                    <option value="Any">学历不限</option>
                    <option value="College">大专及以上</option>
                    <option value="Bachelor">本科及以上</option>
                    <option value="Master">硕士及以上</option>
                    <option value="Doctor">博士</option>
                  </select>
                </div>
              </div>

              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                  gap: "0.6rem",
                }}
              >
                <div>
                  <label className="field-label" htmlFor="manual-skills" style={{ marginTop: 0 }}>
                    技能标签（逗号分隔）
                  </label>
                  <input
                    id="manual-skills"
                    type="text"
                    className="text-input"
                    placeholder="如：Rust, Tokio, PostgreSQL, Kubernetes"
                    value={manualSkills}
                    onChange={(e) => setManualSkills(e.target.value)}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor="manual-url" style={{ marginTop: 0 }}>
                    原职位链接（可选，https://）
                  </label>
                  <input
                    id="manual-url"
                    type="url"
                    className="text-input"
                    placeholder="https://..."
                    value={manualUrl}
                    onChange={(e) => setManualUrl(e.target.value)}
                  />
                </div>
              </div>

              <div>
                <label className="field-label" htmlFor="manual-desc" style={{ marginTop: 0 }}>
                  JD 正文
                </label>
                <textarea
                  id="manual-desc"
                  className="text-input"
                  rows={4}
                  placeholder="粘贴完整职位职责与任职要求..."
                  value={manualDescription}
                  onChange={(e) => setManualDescription(e.target.value)}
                />
              </div>

              <div
                style={{ display: "flex", alignItems: "center", gap: "0.75rem", flexWrap: "wrap" }}
              >
                <button type="submit" className="btn btn-primary btn-sm" disabled={importingManual}>
                  {importingManual ? "保存中..." : "添加并计算匹配分"}
                </button>
                {manualFeedback && (
                  <span
                    className={manualFeedback.type === "ok" ? "inline-ok" : "inline-err"}
                    role={manualFeedback.type === "ok" ? "status" : "alert"}
                  >
                    {manualFeedback.type === "ok" ? "✅ " : "❌ "}
                    {manualFeedback.text}
                  </span>
                )}
              </div>
            </form>
          )}
        </div>
      </div>

      {/* 2. 本地筛选与排序栏 */}
      <div className="card" style={{ marginBottom: "1rem", padding: "0.95rem 1.15rem" }}>
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "0.75rem",
            alignItems: "center",
            justifyContent: "space-between",
          }}
        >
          <div style={{ display: "flex", gap: "0.4rem", flexWrap: "wrap", alignItems: "center" }}>
            <span className="muted" style={{ fontSize: "0.84rem" }}>
              来源：
            </span>
            {[
              { id: "all", label: "全部" },
              { id: "boss", label: "BOSS 直聘" },
              { id: "chinahr", label: "中华英才网" },
              { id: "manual", label: "手动导入" },
            ].map((item) => (
              <button
                key={item.id}
                type="button"
                className={`btn btn-sm ${filterSource === item.id ? "btn-primary" : "btn-ghost"}`}
                onClick={() => setFilterSource(item.id)}
              >
                {item.label}
              </button>
            ))}
          </div>

          <div style={{ display: "flex", gap: "0.55rem", flexWrap: "wrap", alignItems: "center" }}>
            <input
              type="search"
              className="text-input"
              aria-label="本地关键词过滤"
              placeholder="本地过滤职位 / 公司 / 技能..."
              value={filterKeyword}
              onChange={(e) => setFilterKeyword(e.target.value)}
              style={{ width: "210px", padding: "0.38rem 0.65rem", fontSize: "0.85rem" }}
            />

            <select
              aria-label="排序方式"
              className="text-input"
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as "score" | "salary" | "latest")}
              style={{ width: "auto", padding: "0.38rem 0.6rem", fontSize: "0.85rem" }}
            >
              <option value="score">按匹配分排序</option>
              <option value="salary">按薪资排序</option>
              <option value="latest">按最新排序</option>
            </select>

            <label
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: "0.3rem",
                fontSize: "0.85rem",
                cursor: "pointer",
              }}
            >
              <input
                type="checkbox"
                checked={onlyFavorites}
                onChange={(e) => setOnlyFavorites(e.target.checked)}
              />
              只看收藏
            </label>

            <label
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: "0.3rem",
                fontSize: "0.85rem",
                cursor: "pointer",
              }}
            >
              <input
                type="checkbox"
                checked={includeNotInterested}
                onChange={(e) => setIncludeNotInterested(e.target.checked)}
              />
              显示不感兴趣
            </label>
          </div>
        </div>
      </div>

      {/* 3. 职位列表 */}
      {listError && (
        <div className="result-card error" role="alert" style={{ marginBottom: "1rem" }}>
          <span>❌ 加载本地职位失败：{listError}</span>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => void loadCachedJobs()}
          >
            重试
          </button>
        </div>
      )}

      {loadingJobs ? (
        <div className="card empty-state">
          <p className="muted" style={{ margin: 0 }}>
            正在加载职位列表...
          </p>
        </div>
      ) : jobs.length === 0 ? (
        <div className="card empty-state">
          <h3>暂无符合条件的职位</h3>
          <p className="muted">
            你可以先从 BOSS 直聘 / 中华英才网拉取岗位，或展开上方「手动添加 JD」粘贴任意技术岗 JD。
          </p>
        </div>
      ) : (
        <ul className="config-list" aria-label="缓存职位列表">
          {jobs.map((item) => {
            const {
              stored,
              score,
              score_basis: scoreBasis,
              matched_skills: matchedSkills,
              mark,
            } = item;
            const { job } = stored;
            const matchedSet = new Set(matchedSkills.map((s) => s.trim().toLowerCase()));
            const isExpanded = Boolean(expandedScoreIds[stored.id]);
            const isMarking = markingJobId === stored.id;

            return (
              <li key={stored.id} className="card config-item">
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "flex-start",
                    gap: "1rem",
                    flexWrap: "wrap",
                  }}
                >
                  <div style={{ flex: "1 1 320px" }}>
                    <div className="config-title-row">
                      <button
                        type="button"
                        className="btn btn-link"
                        style={{
                          padding: 0,
                          fontSize: "1.05rem",
                          fontWeight: 700,
                          color: "var(--text)",
                          textAlign: "left",
                        }}
                        onClick={() => setSelectedJob(item)}
                      >
                        {job.title}
                      </button>
                      <span className="badge">{formatSourceName(job.source)}</span>
                      {mark?.kind === "favorite" && (
                        <span className="badge badge-accent">已收藏</span>
                      )}
                      {mark?.kind === "applied" && <span className="badge status-ok">已投递</span>}
                      {mark?.kind === "not_interested" && (
                        <span className="badge status-muted">不感兴趣</span>
                      )}
                    </div>

                    <div className="config-meta" style={{ marginTop: "0.35rem" }}>
                      <strong>{job.company}</strong>
                      <span>
                        {job.city}
                        {job.district ? ` · ${job.district}` : ""}
                      </span>
                      <span>{formatExperience(job.min_years)}</span>
                      <span>{formatEducation(job.education)}</span>
                      {stored.hr_active && <span>HR：{stored.hr_active}</span>}
                    </div>
                  </div>

                  <div
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "flex-end",
                      gap: "0.35rem",
                    }}
                  >
                    <strong
                      style={{ fontSize: "1.08rem", color: "var(--accent)" }}
                      title={
                        !job.salary && job.salary_note?.includes("加密")
                          ? "BOSS 直聘对列表页薪资做了字体加密保护，点击详情中的「去原平台沟通 / 投递」可直接查看明文薪资"
                          : undefined
                      }
                    >
                      {formatSalary(job.salary, job.salary_note)}
                    </strong>
                    <div style={{ display: "flex", alignItems: "center", gap: "0.4rem" }}>
                      {score ? (
                        <>
                          <span
                            className={`badge ${scoreBadgeClass(score.total)}`}
                            title={
                              scoreBasis === "prefs_only"
                                ? `仅按求职偏好计算（上传简历后更准确）\n${breakdownTooltip(score.breakdown)}`
                                : breakdownTooltip(score.breakdown)
                            }
                          >
                            {scoreBasis === "prefs_only" ? "偏好匹配" : "匹配"} {score.total} 分
                          </span>
                          <button
                            type="button"
                            className="btn btn-ghost btn-sm"
                            style={{ padding: "0.15rem 0.45rem", fontSize: "0.76rem" }}
                            aria-expanded={isExpanded}
                            onClick={() => toggleBreakdown(stored.id)}
                          >
                            {isExpanded ? "收起明细" : "得分明细"}
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          style={{ padding: "0.15rem 0.55rem", fontSize: "0.78rem" }}
                          onClick={onGoProfile}
                        >
                          上传简历后查看匹配分
                        </button>
                      )}
                    </div>
                  </div>
                </div>

                {/* 6 维度得分明细（PRD JL-10） */}
                {isExpanded && score && (
                  <div
                    aria-label="匹配分六维度明细"
                    style={{
                      padding: "0.7rem 0.85rem",
                      borderRadius: "8px",
                      background: "var(--surface-subtle)",
                      border: "1px solid var(--border)",
                      display: "grid",
                      gridTemplateColumns: "repeat(auto-fit, minmax(140px, 1fr))",
                      gap: "0.55rem",
                    }}
                  >
                    {BREAKDOWN_DIMENSIONS.map((dim) => {
                      const pct = Math.round(
                        Math.max(0, Math.min(1, score.breakdown[dim.key])) * 100,
                      );
                      return (
                        <div key={dim.key} style={{ fontSize: "0.82rem" }}>
                          <div
                            style={{
                              display: "flex",
                              justifyContent: "space-between",
                              marginBottom: "0.2rem",
                            }}
                          >
                            <span>
                              {dim.label} <span className="muted">({dim.weight})</span>
                            </span>
                            <strong>{pct}%</strong>
                          </div>
                          <div
                            style={{
                              height: "6px",
                              borderRadius: "999px",
                              background: "var(--border)",
                              overflow: "hidden",
                            }}
                          >
                            <div
                              style={{
                                width: `${pct}%`,
                                height: "100%",
                                background: "var(--accent)",
                              }}
                            />
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}

                {/* 技能标签（高亮命中技能） */}
                {job.skills.length > 0 && (
                  <div className="badges">
                    {job.skills.map((skill) => {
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
                )}

                {/* 快捷标记 + 查看详情 */}
                <div
                  className="config-actions"
                  style={{ justifyContent: "space-between", paddingTop: "0.2rem" }}
                >
                  <div className="config-actions">
                    <button
                      type="button"
                      className={`btn btn-sm ${mark?.kind === "favorite" ? "btn-primary" : "btn-secondary"}`}
                      disabled={isMarking}
                      onClick={() =>
                        void handleMarkChange(
                          stored.id,
                          mark?.kind === "favorite" ? null : "favorite",
                        )
                      }
                    >
                      {mark?.kind === "favorite" ? "★ 已收藏" : "收藏"}
                    </button>
                    <button
                      type="button"
                      className={`btn btn-sm ${mark?.kind === "applied" ? "btn-primary" : "btn-secondary"}`}
                      disabled={isMarking}
                      onClick={() =>
                        void handleMarkChange(
                          stored.id,
                          mark?.kind === "applied" ? null : "applied",
                        )
                      }
                    >
                      {mark?.kind === "applied" ? "✓ 已投递" : "已投递"}
                    </button>
                    <button
                      type="button"
                      className={`btn btn-sm ${mark?.kind === "not_interested" ? "btn-danger" : "btn-ghost"}`}
                      disabled={isMarking}
                      onClick={() =>
                        void handleMarkChange(
                          stored.id,
                          mark?.kind === "not_interested" ? null : "not_interested",
                        )
                      }
                    >
                      不感兴趣
                    </button>
                  </div>

                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => setSelectedJob(item)}
                  >
                    查看详情与 AI 分析 →
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {hasMoreRemote && jobs.length > 0 && (
        <div style={{ display: "flex", justifyContent: "center", marginTop: "1rem" }}>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={searching}
            onClick={() => void runRemoteSearch(currentPage + 1)}
          >
            {searching ? "正在拉取下一页..." : `拉取更多职位（第 ${currentPage + 1} 页）`}
          </button>
        </div>
      )}
    </section>
  );
}
