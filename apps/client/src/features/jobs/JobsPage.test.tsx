import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { JobsPage } from "./JobsPage";
import * as api from "../../lib/api";

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    sourceList: vi.fn(),
    sourceLogin: vi.fn(),
    sourceSession: vi.fn(),
    profileGet: vi.fn(),
    jobsListCached: vi.fn(),
    jobsSearch: vi.fn(),
    jobsImportManual: vi.fn(),
    jobMark: vi.fn(),
    jobOpenInPlatform: vi.fn(),
    jobDetail: vi.fn(),
    jobInsightLatest: vi.fn(),
    listenJobAnalyzeProgress: vi.fn().mockResolvedValue(() => {}),
    jobAnalyze: vi.fn(),
    openExternalUrl: vi.fn(),
  };
});

const SOURCES: api.SourceDescriptor[] = [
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

const PROFILE: api.UserProfile = {
  id: "p1",
  name: "测试开发者",
  current_resume: {
    id: "r1",
    profile_id: "p1",
    file_name: "resume.pdf",
    format: "pdf",
    raw_text: "5年 Rust 和 TypeScript 后端研发经验",
    structured: {
      name: "张三",
      summary: "资深后端工程师",
      years_of_experience: 5,
      education: "Bachelor",
      target_titles: ["资深 Rust 工程师"],
      skills: ["Rust", "Tokio", "PostgreSQL"],
      work_experiences: [],
      projects: [],
      educations: [],
    },
    redact_pii: true,
    created_at: 100,
    updated_at: 100,
  },
  preferences: {
    keywords: ["Rust"],
    tech_categories: ["后端"],
    cities: ["杭州"],
    salary_min: 25000,
    salary_max: 40000,
    min_years: 3,
    education: "Bachelor",
    company_sizes: [],
    industries: [],
    redact_pii: true,
  },
  updated_at: 100,
};

const SAMPLE_JOBS: api.ScoredJob[] = [
  {
    stored: {
      id: "boss:1001",
      job: {
        source: "boss",
        source_job_id: "1001",
        title: "资深 Rust 后端工程师",
        company: "云帆科技",
        city: "杭州",
        district: "余杭区",
        salary: { min: 25000, max: 40000, months: 14 },
        min_years: 3,
        education: "Bachelor",
        skills: ["Rust", "Tokio", "Kubernetes"],
        description: "负责高并发分布式存储与调度系统研发，熟悉 Rust/Tokio 与云原生编排。",
        url: "https://www.zhipin.com/job_detail/1001.html",
      },
      company_size: "500-999人",
      financing_stage: "C轮",
      industry: "云计算",
      hr_name: "林女士",
      hr_active: "刚刚活跃",
      benefits: ["六险一金", "弹性工作"],
      dedup_key: "云帆科技::资深rust后端工程师::杭州",
      fetched_at: 1700000000,
    },
    score: {
      total: 86,
      breakdown: {
        skills: 0.67,
        keywords: 1.0,
        city: 1.0,
        salary: 1.0,
        experience: 1.0,
        education: 1.0,
      },
    },
    score_basis: "full",
    matched_skills: ["Rust", "Tokio"],
    mark: null,
  },
];

const SAMPLE_INSIGHT: api.JobInsightResponse = {
  record_id: "ins_1",
  job_id: "boss:1001",
  cached: false,
  model_id: "deepseek-chat",
  created_at: 1700000100,
  result: {
    overall_score: 88,
    verdict: "strongly_recommend",
    verdict_summary: "核心 Rust 技术栈高度契合，建议尽快沟通面试。",
    matched_requirements: [
      {
        requirement: "3年以上 Rust 异步服务研发经验",
        resume_evidence: "简历显示具备 5 年 Rust 与 Tokio 后端实战经验",
      },
    ],
    missing_skills: [
      {
        skill: "Kubernetes Operator",
        importance: "hard",
        jd_evidence: "JD 明确要求具备云原生编排与 K8s 运维经验",
        suggestion: "梳理过往容器化部署案例并补齐 K8s 控制器原理",
      },
      {
        skill: "eBPF 性能排查",
        importance: "bonus",
        jd_evidence: "熟悉 Linux 内核观测工具优先",
        suggestion: "了解常见 eBPF 诊断工具作为面试加分项",
      },
    ],
    company_attractiveness: {
      summary: "C 轮云计算赛道，技术氛围较强，薪酬区间有竞争力。",
      highlights: ["14 薪且处于业务扩张期", "核心基础架构岗位技术含金量高"],
      risks: ["成长期公司迭代节奏可能较快"],
      salary_competitiveness: "高于杭州同级岗位中位数",
      disclaimer: "以上公司吸引力评价由 AI 基于 JD 与公开信息推断，仅供参考，请结合面试自行核实。",
    },
    career_outlook: "云原生基础架构方向长期需求稳健，成长空间大。",
    action_suggestions: ["重点准备分布式一致性与 Tokio 异步调度细节"],
    greeting_draft:
      "您好林女士，我有 5 年 Rust/Tokio 高并发后端经验，看到贵司职位非常匹配，期待进一步交流。",
  },
};

describe("JobsPage", () => {
  afterEach(() => {
    cleanup();
  });

  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(api.sourceList).mockResolvedValue(SOURCES);
    vi.mocked(api.sourceSession).mockResolvedValue("LoggedOut");
    vi.mocked(api.profileGet).mockResolvedValue(PROFILE);
    vi.mocked(api.jobsListCached).mockResolvedValue(SAMPLE_JOBS);
    vi.mocked(api.jobInsightLatest).mockResolvedValue(null);
    vi.mocked(api.listenJobAnalyzeProgress).mockResolvedValue(() => {});
    vi.mocked(api.jobAnalyze).mockResolvedValue(SAMPLE_INSIGHT);
    vi.mocked(api.jobOpenInPlatform).mockResolvedValue(undefined);
    vi.mocked(api.openExternalUrl).mockResolvedValue(undefined);
  });

  it("renders job list with match score, breakdown, matched skills, and toggles favorite mark", async () => {
    vi.mocked(api.jobMark).mockResolvedValue([
      { job_id: "boss:1001", kind: "favorite", reason: null, updated_at: 200 },
    ]);

    render(<JobsPage />);

    // 渲染职位名称、薪资、匹配分
    expect(await screen.findByText("资深 Rust 后端工程师")).toBeInTheDocument();
    expect(screen.getByText("25-40K·14薪")).toBeInTheDocument();
    expect(screen.getByText("匹配 86 分")).toBeInTheDocument();

    // 命中技能高亮标记
    const matchedRust = screen.getByText("✓ Rust");
    expect(matchedRust).toHaveAttribute("data-matched", "true");
    const unmatchedK8s = screen.getByText("Kubernetes");
    expect(unmatchedK8s).toHaveAttribute("data-matched", "false");

    // 展开 6 维度得分明细
    fireEvent.click(screen.getByRole("button", { name: "得分明细" }));
    expect(screen.getByLabelText("匹配分六维度明细")).toBeInTheDocument();
    expect(screen.getByText("67%")).toBeInTheDocument();

    // 切换收藏标记
    fireEvent.click(screen.getByRole("button", { name: "收藏" }));
    await waitFor(() => {
      expect(api.jobMark).toHaveBeenCalledWith({
        job_id: "boss:1001",
        kind: "favorite",
      });
    });
    expect(await screen.findByRole("button", { name: "★ 已收藏" })).toBeInTheDocument();

    // 再次点击取消收藏
    vi.mocked(api.jobMark).mockResolvedValue([]);
    fireEvent.click(screen.getByRole("button", { name: "★ 已收藏" }));
    await waitFor(() => {
      expect(api.jobMark).toHaveBeenCalledWith({
        job_id: "boss:1001",
        kind: null,
      });
    });
  });

  it("opens job detail, runs AI match analysis, shows missing skills, disclaimer, and opens external URL", async () => {
    render(<JobsPage />);

    expect(await screen.findByText("资深 Rust 后端工程师")).toBeInTheDocument();

    // 点击进入详情面板
    fireEvent.click(screen.getByRole("button", { name: "查看详情与 AI 分析 →" }));

    await waitFor(() => {
      expect(api.jobInsightLatest).toHaveBeenCalledWith("boss:1001");
    });

    // 主按钮在 JobFinder 内置浏览器（移动端唤起原平台 App）中打开原职位页
    const platformBtn = screen.getByRole("button", { name: "去原平台沟通 / 投递" });
    expect(platformBtn).toBeEnabled();
    fireEvent.click(platformBtn);
    await waitFor(() => {
      expect(api.jobOpenInPlatform).toHaveBeenCalledWith("boss:1001");
    });

    // 次要按钮仍支持在系统默认浏览器中打开
    const externalBtn = screen.getByRole("button", { name: "系统浏览器打开 ↗" });
    expect(externalBtn).toBeEnabled();
    fireEvent.click(externalBtn);
    await waitFor(() => {
      expect(api.openExternalUrl).toHaveBeenCalledWith(
        "https://www.zhipin.com/job_detail/1001.html",
      );
    });

    // 触发 AI 匹配度分析
    fireEvent.click(screen.getByRole("button", { name: "✨ AI 匹配度分析" }));
    await waitFor(() => {
      expect(api.jobAnalyze).toHaveBeenCalledWith({
        job_id: "boss:1001",
        force_refresh: false,
      });
    });

    // 展示结论、欠缺能力（区分硬性要求 / 加分项）、免责声明与打招呼语
    expect(await screen.findByText("强烈推荐")).toBeInTheDocument();
    expect(screen.getByText("综合匹配度：88 / 100")).toBeInTheDocument();
    expect(screen.getByText("Kubernetes Operator")).toBeInTheDocument();
    expect(screen.getByText("硬性要求")).toBeInTheDocument();
    expect(screen.getByText("eBPF 性能排查")).toBeInTheDocument();
    expect(screen.getByText("加分项")).toBeInTheDocument();
    expect(screen.getByText(/以上公司吸引力评价由 AI 基于 JD 与公开信息推断/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "一键复制打招呼语" })).toBeInTheDocument();
  });

  it("shows friendly Chinese prompt when online search returns source.needs_user_action", async () => {
    vi.mocked(api.jobsSearch).mockRejectedValue({
      code: "source.needs_user_action",
      message: "captcha required",
    });

    render(<JobsPage />);

    // 偏好已自动预填
    await waitFor(() => {
      expect(screen.getByLabelText("搜索关键词")).toHaveValue("Rust");
      expect(screen.getByLabelText("目标城市")).toHaveValue("杭州");
    });

    fireEvent.click(screen.getByRole("button", { name: "从平台拉取职位" }));

    expect(
      await screen.findByText(/招聘平台触发了安全验证，请在弹出的窗口中由本人完成验证后重试/),
    ).toBeInTheDocument();
  });

  it("shows live progress bar and backend stage updates while AI job analysis is running", async () => {
    vi.mocked(api.jobsListCached).mockResolvedValue(SAMPLE_JOBS);
    const progressRef: { current: ((p: api.JobAnalyzeProgress) => void) | null } = {
      current: null,
    };
    vi.mocked(api.listenJobAnalyzeProgress).mockImplementation(async (handler) => {
      progressRef.current = handler;
      return () => {};
    });

    let resolveAnalyze!: (val: api.JobInsightResponse) => void;
    vi.mocked(api.jobAnalyze).mockImplementation(
      () =>
        new Promise<api.JobInsightResponse>((resolve) => {
          resolveAnalyze = resolve;
        }),
    );

    render(<JobsPage />);
    expect(await screen.findByText("资深 Rust 后端工程师")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "查看详情与 AI 分析 →" }));
    await waitFor(() => {
      expect(api.jobInsightLatest).toHaveBeenCalledWith("boss:1001");
    });

    fireEvent.click(screen.getByRole("button", { name: "✨ AI 匹配度分析" }));

    await waitFor(() => {
      expect(screen.getByRole("progressbar", { name: "AI 匹配度分析进度" })).toBeInTheDocument();
    });

    act(() => {
      progressRef.current?.({
        job_id: "boss:1001",
        stage: "calling_ai",
        percent: 50,
        message: "正在调用 AI 模型（deepseek-chat）深度比对简历与 JD...",
      });
    });

    await waitFor(() => {
      expect(screen.getByText(/正在调用 AI 模型（deepseek-chat）/)).toBeInTheDocument();
      expect(screen.getByRole("progressbar", { name: "AI 匹配度分析进度" })).toHaveAttribute(
        "aria-valuenow",
        "50",
      );
    });

    act(() => {
      resolveAnalyze(SAMPLE_INSIGHT);
    });

    expect(await screen.findByText("强烈推荐")).toBeInTheDocument();
    expect(
      screen.queryByRole("progressbar", { name: "AI 匹配度分析进度" }),
    ).not.toBeInTheDocument();
  });
});
