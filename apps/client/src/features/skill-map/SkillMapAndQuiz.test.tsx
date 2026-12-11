import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SkillMapPage } from "./SkillMapPage";
import { SkillQuizPage } from "../skill-quiz/SkillQuizPage";
import * as api from "../../lib/api";

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    skillMapList: vi.fn(),
    skillMapGenerate: vi.fn(),
    listenSkillMapProgress: vi.fn().mockResolvedValue(() => {}),
    quizList: vi.fn(),
    quizAttempts: vi.fn(),
    quizGenerate: vi.fn(),
    quizSubmit: vi.fn(),
  };
});

const SAMPLE_SKILL_MAP: api.SkillMapReport = {
  id: "sm-1",
  keyword: "Rust 后端",
  city: "杭州",
  sample_count: 12,
  summary: "杭州 Rust 后端岗位高度看重异步并发与云原生基础设施经验。",
  tags: [
    {
      name: "Rust",
      category: "language",
      frequency_percent: 95,
      required_percent: 90,
      aliases: ["Rustlang"],
      source_job_titles: ["Rust 后端工程师", "基础架构工程师"],
      user_has: true,
    },
    {
      name: "Kubernetes",
      category: "tool",
      frequency_percent: 78,
      required_percent: 55,
      aliases: ["K8s"],
      source_job_titles: ["云原生后端工程师"],
      user_has: false,
    },
  ],
  filtered_out: [
    {
      requirement: "35岁以下，精通 Java/Go/Rust/C++ 全部技术栈",
      reason_type: "discriminatory",
      explanation: "包含年龄限制涉嫌就业歧视，且同时堆砌多套互斥后端技术栈。",
    },
    {
      requirement: "抗压能力强、具备狼性精神",
      reason_type: "vague",
      explanation: "属于无法量化评估的空泛套话，不构成真实技术门槛。",
    },
  ],
  model_id: "deepseek-chat",
  created_at: 1733720000,
};

const SAMPLE_QUIZ: api.QuizRecord = {
  id: "quiz-1",
  title: "Rust 与 Tokio 核心能力测验",
  difficulty: "senior",
  skills: ["Rust", "Tokio"],
  model_id: "deepseek-chat",
  created_at: 1733721000,
  questions: [
    {
      id: "q1",
      skill: "Rust",
      difficulty: "senior",
      kind: "single_choice",
      prompt: "哪个智能指针支持多线程共享所有权？",
      options: ["A. Rc", "B. Arc", "C. Box", "D. RefCell"],
      correct_answers: ["B"],
      reference_explanation: "Arc 使用原子引用计数，满足 Send + Sync。",
    },
    {
      id: "q2",
      skill: "Tokio",
      difficulty: "senior",
      kind: "short_answer",
      prompt: "简述在 Tokio async 函数中直接执行阻塞 IO 的危害及处理方式。",
      options: [],
      correct_answers: ["阻塞 worker 线程导致调度饥饿", "使用 spawn_blocking"],
      reference_explanation: "应通过 tokio::task::spawn_blocking 将阻塞调用隔离到专用线程池。",
    },
    {
      id: "q3",
      skill: "Rust",
      difficulty: "senior",
      kind: "true_false",
      prompt: "Rust 中所有类型都默认实现 Copy trait。",
      options: ["true. 正确", "false. 错误"],
      correct_answers: ["false"],
      reference_explanation: "只有显式标记且所有字段都满足 Copy 的类型才实现 Copy。",
    },
  ],
};

const SAMPLE_ATTEMPT: api.QuizAttemptReport = {
  id: "att-1",
  quiz_id: "quiz-1",
  total_score: 90,
  summary: "所有权与异步调度基础扎实，建议进一步强化高并发取消安全实践。",
  graded_questions: [
    {
      question_id: "q1",
      skill: "Rust",
      score: 100,
      max_score: 100,
      is_correct: true,
      excluded_as_invalid: false,
      feedback: "回答正确。",
      reference_answer: "Arc 使用原子引用计数，满足 Send + Sync。",
    },
    {
      question_id: "q2",
      skill: "Tokio",
      score: 80,
      max_score: 100,
      is_correct: true,
      excluded_as_invalid: false,
      feedback: "准确指出阻塞 worker 线程池问题，建议补充 spawn_blocking 细节。",
      reference_answer: "应通过 tokio::task::spawn_blocking 将阻塞调用隔离到专用线程池。",
    },
    {
      question_id: "q3",
      skill: "Rust",
      score: 0,
      max_score: 0,
      is_correct: false,
      excluded_as_invalid: true,
      feedback: "已标记为题目有误，本题不计入总分。",
      reference_answer: "只有显式标记且所有字段都满足 Copy 的类型才实现 Copy。",
    },
  ],
  skill_mastery: [
    {
      skill: "Rust",
      mastery_percent: 100,
      gap_note: "智能指针与并发模型掌握程度与简历自述一致。",
    },
    {
      skill: "Tokio",
      mastery_percent: 80,
      gap_note: "原理清晰，但阻塞隔离的工程落地细节略弱于高级岗位预期。",
    },
  ],
  improvement_plan: [
    {
      priority: "medium",
      topic: "Tokio 背压与优雅停机实践",
      learning_path: "结合官方文档实现带限流与取消信号的异步服务。",
      resource_types: ["官方文档", "开源示例"],
      estimated_hours: 4,
    },
    {
      priority: "high",
      topic: "Tokio 调度器与阻塞任务隔离",
      learning_path: "系统梳理 spawn_blocking 与 Rayon 线程池协作模式。",
      resource_types: ["官方文档", "实战项目"],
      estimated_hours: 6,
    },
  ],
  created_at: 1733722000,
};

describe("SkillMapPage and SkillQuizPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(api.listenSkillMapProgress).mockResolvedValue(() => {});
  });

  afterEach(() => {
    cleanup();
  });

  it("SkillMapPage generates report, renders grouped skill tags and filtered requirements, and starts quiz for missing skills", async () => {
    vi.mocked(api.skillMapList).mockResolvedValue([]);
    vi.mocked(api.skillMapGenerate).mockResolvedValue(SAMPLE_SKILL_MAP);
    const onStartQuizWithSkills = vi.fn();

    render(<SkillMapPage onStartQuizWithSkills={onStartQuizWithSkills} />);

    await waitFor(() => {
      expect(api.skillMapList).toHaveBeenCalledTimes(1);
    });

    fireEvent.change(screen.getByLabelText("职位关键词 / 职位名"), {
      target: { value: "Rust 后端" },
    });
    fireEvent.change(screen.getByLabelText("城市（可选）"), {
      target: { value: "杭州" },
    });
    fireEvent.change(screen.getByLabelText(/补充 JD 原文/), {
      target: { value: "JD 样本一：熟悉 Rust 与 Tokio\n---\nJD 样本二：熟悉 Kubernetes" },
    });

    fireEvent.click(screen.getByRole("button", { name: "生成能力画像" }));

    await waitFor(() => {
      expect(api.skillMapGenerate).toHaveBeenCalledWith({
        keyword: "Rust 后端",
        city: "杭州",
        extra_jds: ["JD 样本一：熟悉 Rust 与 Tokio", "JD 样本二：熟悉 Kubernetes"],
      });
    });

    // 摘要、样本数与模型
    expect(screen.getByText(SAMPLE_SKILL_MAP.summary)).toBeInTheDocument();
    expect(screen.getByText(/样本 JD：12 份/)).toBeInTheDocument();
    expect(screen.getByText("deepseek-chat")).toBeInTheDocument();

    // 分组标签、别名、频率与简历对照徽标
    expect(screen.getByText(/编程语言（1）/)).toBeInTheDocument();
    expect(screen.getByText(/工具与基础设施（1）/)).toBeInTheDocument();
    expect(screen.getByText("Rust")).toBeInTheDocument();
    expect(screen.getByText("Kubernetes")).toBeInTheDocument();
    expect(screen.getByText("K8s")).toBeInTheDocument();
    expect(screen.getByText("95%")).toBeInTheDocument();
    expect(screen.getByText("78%")).toBeInTheDocument();
    expect(screen.getByText("已具备")).toBeInTheDocument();
    expect(screen.getByText("待补齐")).toBeInTheDocument();

    // 已剔除的不合理要求专区
    expect(screen.getByText(/已剔除的不合理要求（2）/)).toBeInTheDocument();
    expect(screen.getByText("涉嫌违规歧视")).toBeInTheDocument();
    expect(screen.getByText("空泛描述")).toBeInTheDocument();
    expect(screen.getByText(SAMPLE_SKILL_MAP.filtered_out[0].requirement)).toBeInTheDocument();
    expect(screen.getByText(SAMPLE_SKILL_MAP.filtered_out[0].explanation)).toBeInTheDocument();

    // 针对欠缺技能生成测验
    fireEvent.click(screen.getByRole("button", { name: /针对欠缺技能生成测验/ }));
    expect(onStartQuizWithSkills).toHaveBeenCalledWith(["Kubernetes"]);
  });

  it("SkillMapPage renders live progress bar while generating skill map", async () => {
    vi.mocked(api.skillMapList).mockResolvedValue([]);
    const progressRef: { current: ((p: api.SkillMapProgress) => void) | null } = {
      current: null,
    };
    vi.mocked(api.listenSkillMapProgress).mockImplementation(async (handler) => {
      progressRef.current = handler;
      return () => {};
    });

    let resolveGenerate!: (val: api.SkillMapReport) => void;
    vi.mocked(api.skillMapGenerate).mockImplementation(
      () =>
        new Promise<api.SkillMapReport>((resolve) => {
          resolveGenerate = resolve;
        }),
    );

    render(<SkillMapPage />);

    await waitFor(() => {
      expect(api.skillMapList).toHaveBeenCalledTimes(1);
    });

    fireEvent.change(screen.getByLabelText("职位关键词 / 职位名"), {
      target: { value: "Rust 后端" },
    });
    fireEvent.click(screen.getByRole("button", { name: "生成能力画像" }));

    await waitFor(() => {
      expect(screen.getByRole("progressbar", { name: "能力画像生成进度" })).toBeInTheDocument();
    });

    act(() => {
      progressRef.current?.({
        stage: "calling_ai",
        percent: 50,
        message: "正在调用 AI 模型（deepseek-chat）归纳核心能力标签与过滤不合理要求...",
      });
    });

    await waitFor(() => {
      expect(screen.getByText(/正在调用 AI 模型（deepseek-chat）/)).toBeInTheDocument();
      expect(screen.getByRole("progressbar", { name: "能力画像生成进度" })).toHaveAttribute(
        "aria-valuenow",
        "50",
      );
    });

    act(() => {
      resolveGenerate(SAMPLE_SKILL_MAP);
    });

    await waitFor(() => {
      expect(screen.getByText(SAMPLE_SKILL_MAP.summary)).toBeInTheDocument();
      expect(
        screen.queryByRole("progressbar", { name: "能力画像生成进度" }),
      ).not.toBeInTheDocument();
    });
  });

  it("SkillQuizPage generates quiz, answers single choice and short answer, flags invalid question, submits and renders report", async () => {
    vi.mocked(api.quizList).mockResolvedValue([]);
    vi.mocked(api.quizAttempts).mockResolvedValue([]);
    vi.mocked(api.quizGenerate).mockResolvedValue(SAMPLE_QUIZ);
    vi.mocked(api.quizSubmit).mockResolvedValue(SAMPLE_ATTEMPT);

    render(<SkillQuizPage initialSkills={["Rust", "Tokio"]} />);

    await waitFor(() => {
      expect(api.quizList).toHaveBeenCalledTimes(1);
      expect(api.quizAttempts).toHaveBeenCalledTimes(1);
    });

    expect(screen.getByLabelText(/技能范围/)).toHaveValue("Rust, Tokio");

    fireEvent.change(screen.getByLabelText("难度级别"), { target: { value: "senior" } });
    fireEvent.change(screen.getByLabelText("题量"), { target: { value: "5" } });
    fireEvent.click(screen.getByRole("button", { name: "生成测验题" }));

    await waitFor(() => {
      expect(api.quizGenerate).toHaveBeenCalledWith({
        skills: ["Rust", "Tokio"],
        difficulty: "senior",
        question_count: 5,
      });
    });

    // 作答单选题
    fireEvent.click(screen.getByLabelText("B. Arc"));

    // 作答简答题
    fireEvent.change(screen.getByLabelText("Tokio 简答题作答"), {
      target: { value: "会阻塞 worker 线程池导致任务饥饿，应使用 spawn_blocking。" },
    });

    // 标记第 3 题为有误不计分
    const invalidCheckboxes = screen.getAllByLabelText("反馈题目有误（不计分）");
    expect(invalidCheckboxes).toHaveLength(3);
    fireEvent.click(invalidCheckboxes[2]);

    // 提交
    fireEvent.click(screen.getByRole("button", { name: "提交并生成提升方案" }));

    await waitFor(() => {
      expect(api.quizSubmit).toHaveBeenCalledWith({
        quiz_id: "quiz-1",
        answers: [
          {
            question_id: "q1",
            selected: ["B"],
            text_answer: null,
            reported_invalid: false,
          },
          {
            question_id: "q2",
            selected: [],
            text_answer: "会阻塞 worker 线程池导致任务饥饿，应使用 spawn_blocking。",
            reported_invalid: false,
          },
          {
            question_id: "q3",
            selected: [],
            text_answer: null,
            reported_invalid: true,
          },
        ],
      });
    });

    // 校验总分、总结、掌握度与偏差说明
    expect(screen.getByText("90")).toBeInTheDocument();
    expect(screen.getByText(SAMPLE_ATTEMPT.summary)).toBeInTheDocument();
    expect(screen.getByText("智能指针与并发模型掌握程度与简历自述一致。")).toBeInTheDocument();
    expect(
      screen.getByText("原理清晰，但阻塞隔离的工程落地细节略弱于高级岗位预期。"),
    ).toBeInTheDocument();

    // 校验提升方案与优先级排序
    expect(screen.getByText("高优先级")).toBeInTheDocument();
    expect(screen.getByText("中优先级")).toBeInTheDocument();
    expect(screen.getByText("Tokio 调度器与阻塞任务隔离")).toBeInTheDocument();
    expect(screen.getByText("预计 6 小时")).toBeInTheDocument();

    // 校验逐题批改中的“已排除不计分”标注
    expect(screen.getByText("已排除不计分")).toBeInTheDocument();
  });
});
