import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../../lib/api";
import { ProfilePage } from "./ProfilePage";
import { ResumeReviewPage } from "../resume-review/ResumeReviewPage";

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    profileGet: vi.fn(),
    prefsSet: vi.fn(),
    pickResumeFile: vi.fn(),
    listenResumeImportProgress: vi.fn().mockResolvedValue(() => {}),
    listenResumeReviewProgress: vi.fn().mockResolvedValue(() => {}),
    profileImportResumeFile: vi.fn(),
    profileImportResumeText: vi.fn(),
    profileUpdateResume: vi.fn(),
    resumeReview: vi.fn(),
    resumeReviewHistory: vi.fn(),
  };
});

const EMPTY_PROFILE: api.UserProfile = {
  id: "user-1",
  name: "求职者",
  current_resume: null,
  preferences: {
    keywords: ["React"],
    tech_categories: [],
    cities: ["上海"],
    salary_min: 25000,
    salary_max: 40000,
    min_years: null,
    education: null,
    company_sizes: [],
    industries: [],
    redact_pii: true,
  },
  updated_at: 1700000000,
};

const IMPORTED_OUTPUT: api.ImportResumeOutput = {
  resume: {
    id: "res-1",
    profile_id: "user-1",
    file_name: null,
    format: "markdown",
    raw_text: "# 个人简历\n负责前端架构设计",
    structured: {
      name: null,
      summary: "5 年前端开发经验，擅长 React 与性能优化。",
      years_of_experience: 5,
      education: "Bachelor",
      target_titles: ["高级前端工程师"],
      skills: ["TypeScript", "React", "Vite"],
      work_experiences: [],
      projects: [],
      educations: [],
    },
    redact_pii: true,
    created_at: 1700000100,
    updated_at: 1700000100,
  },
  ai_parsed: true,
  redacted_counts: {
    phones: 1,
    emails: 2,
    id_cards: 0,
    names: 1,
  },
  warning: null,
};

const REVIEW_RESPONSE_NEW: api.ResumeReviewResponse = {
  record_id: "rev-2",
  cached: false,
  model_id: "deepseek-chat",
  created_at: 1700002000,
  result: {
    overall_score: 86,
    target_role: "高级前端工程师",
    role_match_score: 90,
    summary: "整体技术栈与目标岗位高度契合，建议进一步量化核心项目的性能收益。",
    dimensions: [
      { dimension: "内容完整度", score: 88, comment: "核心经历与技术栈覆盖完整。" },
      { dimension: "经历相关性", score: 92, comment: "与高级前端岗位要求高度一致。" },
      { dimension: "成果量化", score: 74, comment: "部分项目缺少具体指标提升数据。" },
      { dimension: "技能呈现", score: 89, comment: "核心技能分类清晰。" },
      { dimension: "结构与表达", score: 85, comment: "排版简洁，动词表达有力。" },
    ],
    strengths: ["具备大型 React 架构治理经验", "熟悉 TypeScript 与工程化体系"],
    suggestions: [
      {
        section: "工作经历",
        priority: "high",
        issue: "描述偏过程，缺少可衡量的业务或性能结果",
        original: "负责公司中台系统的前端性能优化工作",
        suggested: "主导中台首屏渲染与包体优化，LCP 从 3.4s 降至 1.2s，核心页面崩溃率下降 60%",
      },
    ],
  },
};

const REVIEW_RESPONSE_OLD: api.ResumeReviewResponse = {
  ...REVIEW_RESPONSE_NEW,
  record_id: "rev-1",
  cached: true,
  created_at: 1700001000,
  result: {
    ...REVIEW_RESPONSE_NEW.result,
    overall_score: 78,
  },
};

describe("ProfilePage & ResumeReviewPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(api.listenResumeImportProgress).mockResolvedValue(() => {});
    vi.mocked(api.listenResumeReviewProgress).mockResolvedValue(() => {});
  });

  afterEach(() => {
    cleanup();
  });

  it("ProfilePage imports pasted resume, shows redaction counts, and saves preferences", async () => {
    vi.mocked(api.profileGet).mockResolvedValue(EMPTY_PROFILE);
    vi.mocked(api.profileImportResumeText).mockResolvedValue(IMPORTED_OUTPUT);
    vi.mocked(api.prefsSet).mockImplementation(async (prefs) => ({
      ...EMPTY_PROFILE,
      preferences: prefs,
    }));

    render(<ProfilePage />);

    await waitFor(() => {
      expect(screen.getByText("简历档案与求职偏好")).toBeInTheDocument();
    });

    // 粘贴简历正文并导入
    const textarea = screen.getByLabelText("粘贴简历正文（纯文本 / Markdown）");
    fireEvent.change(textarea, {
      target: { value: "# 张三\n手机：13800138000\n邮箱：a@b.com / c@d.com\n熟练掌握 React" },
    });
    fireEvent.click(screen.getByRole("button", { name: "导入并解析简历" }));

    await waitFor(() => {
      expect(api.profileImportResumeText).toHaveBeenCalledWith(
        expect.objectContaining({
          parse_with_ai: true,
          redact_pii: true,
        }),
      );
      expect(
        screen.getByText(/已脱敏 4 处（手机号 1、邮箱 2、证件号 0、姓名 1）/),
      ).toBeInTheDocument();
    });

    // 确认结构化表单已回填
    expect(screen.getByLabelText("工作年限（年）")).toHaveValue(5);
    expect(screen.getByLabelText("核心技能标签（逗号分隔）")).toHaveValue(
      "TypeScript, React, Vite",
    );

    // 编辑并保存求职偏好
    fireEvent.change(screen.getByLabelText("期望关键词（逗号分隔）"), {
      target: { value: "React, Rust" },
    });
    fireEvent.change(screen.getByLabelText("期望城市（逗号分隔）"), {
      target: { value: "上海, 杭州" },
    });
    fireEvent.change(screen.getByLabelText("最低期望月薪（元）"), {
      target: { value: "30000" },
    });
    fireEvent.change(screen.getByLabelText("最高期望月薪（元）"), {
      target: { value: "50000" },
    });

    fireEvent.click(screen.getByRole("button", { name: "保存求职偏好" }));

    await waitFor(() => {
      expect(api.prefsSet).toHaveBeenCalledWith(
        expect.objectContaining({
          keywords: ["React", "Rust"],
          cities: ["上海", "杭州"],
          salary_min: 30000,
          salary_max: 50000,
          redact_pii: true,
        }),
      );
      expect(screen.getByText(/求职偏好已保存/)).toBeInTheDocument();
    });
  });

  it("ResumeReviewPage runs review and renders overall score, dimensions, and original-to-suggested cards", async () => {
    vi.mocked(api.resumeReviewHistory).mockResolvedValue([REVIEW_RESPONSE_OLD]);
    vi.mocked(api.resumeReview).mockResolvedValue(REVIEW_RESPONSE_NEW);

    render(<ResumeReviewPage />);

    await waitFor(() => {
      expect(screen.getByText("AI 简历诊断")).toBeInTheDocument();
      expect(screen.getByText("78")).toBeInTheDocument();
    });

    fireEvent.change(screen.getByLabelText("目标岗位方向（可选，留空自动使用求职偏好）"), {
      target: { value: "高级前端工程师" },
    });
    fireEvent.click(screen.getByLabelText("强制重新分析（忽略缓存）"));
    fireEvent.click(screen.getByRole("button", { name: "开始 AI 简历诊断" }));

    await waitFor(() => {
      expect(api.resumeReview).toHaveBeenCalledWith({
        target_role: "高级前端工程师",
        force_refresh: true,
      });
      expect(screen.getByText("86")).toBeInTheDocument();
      expect(screen.getByText("90")).toBeInTheDocument();
    });

    // 历史分数变化 (+8 分)
    expect(screen.getByText("+8 分")).toBeInTheDocument();
    // 5 个维度评分
    expect(screen.getByText("内容完整度")).toBeInTheDocument();
    expect(screen.getByText("经历相关性")).toBeInTheDocument();
    expect(screen.getByText("成果量化")).toBeInTheDocument();
    expect(screen.getByText("技能呈现")).toBeInTheDocument();
    expect(screen.getByText("结构与表达")).toBeInTheDocument();
    // 简历亮点与原句→建议句
    expect(screen.getByText("具备大型 React 架构治理经验")).toBeInTheDocument();
    expect(screen.getByText("负责公司中台系统的前端性能优化工作")).toBeInTheDocument();
    expect(
      screen.getByText("主导中台首屏渲染与包体优化，LCP 从 3.4s 降至 1.2s，核心页面崩溃率下降 60%"),
    ).toBeInTheDocument();
  });

  it("ResumeReviewPage shows guidance buttons for profile.no_resume and ai.not_configured", async () => {
    vi.mocked(api.resumeReviewHistory).mockResolvedValue([]);
    vi.mocked(api.resumeReview).mockRejectedValueOnce({
      code: "profile.no_resume",
      message: "未找到简历",
    });

    const onGoProfile = vi.fn();
    const onOpenModelSettings = vi.fn();

    render(
      <ResumeReviewPage onGoProfile={onGoProfile} onOpenModelSettings={onOpenModelSettings} />,
    );

    await waitFor(() => {
      expect(screen.getByText("还没有简历诊断报告")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "开始 AI 简历诊断" }));
    await waitFor(() => {
      expect(screen.getByText("尚未导入简历")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "前往导入简历" }));
    expect(onGoProfile).toHaveBeenCalledTimes(1);

    vi.mocked(api.resumeReview).mockRejectedValueOnce({
      code: "ai.not_configured",
      message: "未配置模型",
    });
    fireEvent.click(screen.getByRole("button", { name: "开始 AI 简历诊断" }));
    await waitFor(() => {
      expect(screen.getByText("尚未配置 AI 模型")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "前往配置 AI 模型" }));
    expect(onOpenModelSettings).toHaveBeenCalledTimes(1);
  });

  it("ProfilePage renders live progress bar while importing resume", async () => {
    vi.mocked(api.profileGet).mockResolvedValue(EMPTY_PROFILE);
    const progressRef: { current: ((p: api.ResumeImportProgress) => void) | null } = {
      current: null,
    };
    vi.mocked(api.listenResumeImportProgress).mockImplementation(async (handler) => {
      progressRef.current = handler;
      return () => {};
    });

    let resolveImport!: (val: api.ImportResumeOutput) => void;
    vi.mocked(api.profileImportResumeText).mockImplementation(
      () =>
        new Promise<api.ImportResumeOutput>((resolve) => {
          resolveImport = resolve;
        }),
    );

    render(<ProfilePage />);

    await waitFor(() => {
      expect(screen.getByText("简历档案与求职偏好")).toBeInTheDocument();
    });

    const textarea = screen.getByLabelText("粘贴简历正文（纯文本 / Markdown）");
    fireEvent.change(textarea, {
      target: { value: "5年 Go / Rust 后端开发经验" },
    });
    fireEvent.click(screen.getByRole("button", { name: "导入并解析简历" }));

    await waitFor(() => {
      expect(screen.getByRole("progressbar", { name: "简历解析进度" })).toBeInTheDocument();
    });

    act(() => {
      progressRef.current?.({
        stage: "ai_parsing",
        percent: 55,
        message: "正在调用 AI 模型（deepseek-chat）提取结构化经历与技能（最长等待 45 秒）...",
      });
    });

    await waitFor(() => {
      expect(screen.getByText(/正在调用 AI 模型（deepseek-chat）/)).toBeInTheDocument();
      expect(screen.getByRole("progressbar", { name: "简历解析进度" })).toHaveAttribute(
        "aria-valuenow",
        "55",
      );
    });

    act(() => {
      resolveImport(IMPORTED_OUTPUT);
    });

    await waitFor(() => {
      expect(screen.getByText("简历导入成功")).toBeInTheDocument();
      expect(screen.queryByRole("progressbar", { name: "简历解析进度" })).not.toBeInTheDocument();
    });
  });

  it("ResumeReviewPage renders live progress bar while diagnosing resume", async () => {
    vi.mocked(api.resumeReviewHistory).mockResolvedValue([]);
    const progressRef: { current: ((p: api.ResumeReviewProgress) => void) | null } = {
      current: null,
    };
    vi.mocked(api.listenResumeReviewProgress).mockImplementation(async (handler) => {
      progressRef.current = handler;
      return () => {};
    });

    let resolveReview!: (val: api.ResumeReviewResponse) => void;
    vi.mocked(api.resumeReview).mockImplementation(
      () =>
        new Promise<api.ResumeReviewResponse>((resolve) => {
          resolveReview = resolve;
        }),
    );

    render(<ResumeReviewPage />);

    await waitFor(() => {
      expect(screen.getByText("还没有简历诊断报告")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "开始 AI 简历诊断" }));

    await waitFor(() => {
      expect(screen.getByRole("progressbar", { name: "AI 简历诊断进度" })).toBeInTheDocument();
    });

    act(() => {
      progressRef.current?.({
        stage: "calling_ai",
        percent: 50,
        message: "正在调用 AI 模型（deepseek-chat）从 5 个维度深度诊断简历...",
      });
    });

    await waitFor(() => {
      expect(screen.getByText(/正在调用 AI 模型（deepseek-chat）/)).toBeInTheDocument();
      expect(screen.getByRole("progressbar", { name: "AI 简历诊断进度" })).toHaveAttribute(
        "aria-valuenow",
        "50",
      );
    });

    act(() => {
      resolveReview(REVIEW_RESPONSE_NEW);
    });

    await waitFor(() => {
      expect(screen.getByText("多维度评分与点评")).toBeInTheDocument();
      expect(
        screen.queryByRole("progressbar", { name: "AI 简历诊断进度" }),
      ).not.toBeInTheDocument();
    });
  });
});
