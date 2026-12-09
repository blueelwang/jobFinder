import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ModelWizard } from "./ModelWizard";
import * as api from "../../lib/api";

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    aiTestConnection: vi.fn(),
    aiSaveConfig: vi.fn(),
    aiFetchModels: vi.fn(),
    openExternalUrl: vi.fn(),
  };
});

const PROVIDERS: api.ProviderInfo[] = [
  {
    id: "deepseek",
    name: "DeepSeek（深度求索）",
    description: "国产高性价比模型",
    group: "domestic",
    protocol: "openai_compat",
    base_url: "https://api.deepseek.com/v1",
    console_url: "https://platform.deepseek.com/api_keys",
    billing_url: "https://platform.deepseek.com/top_up",
    key_prefix: "sk-",
    badges: ["新手推荐", "国内直连"],
    needs_overseas_network: false,
    order: 1,
    priority: "p0",
    tutorial_steps: ["步骤 1：登录官网", "步骤 2：创建 Key"],
    models: [
      {
        id: "deepseek-chat",
        name: "DeepSeek-V3（日常主力）",
        badges: ["推荐", "便宜"],
        estimated_cost_hint: "分析一次简历约 ¥0.01（仅供参考）",
        recommended: true,
      },
    ],
  },
  {
    id: "openai",
    name: "OpenAI（GPT）",
    description: "GPT 系列",
    group: "foreign",
    protocol: "openai_compat",
    base_url: "https://api.openai.com/v1",
    console_url: "https://platform.openai.com/api-keys",
    billing_url: "https://platform.openai.com/settings/organization/billing/overview",
    key_prefix: "sk-",
    badges: ["需要海外网络"],
    needs_overseas_network: true,
    order: 101,
    priority: "p0",
    tutorial_steps: ["打开 OpenAI 控制台"],
    models: [
      {
        id: "gpt-4o-mini",
        name: "GPT-4o mini",
        badges: ["推荐"],
        estimated_cost_hint: "约 ¥0.01",
        recommended: true,
      },
    ],
  },
];

describe("ModelWizard", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("selects DeepSeek first by default and completes 3-step happy path", async () => {
    const savedRecord: api.AiConfigRecord = {
      id: "cfg-1",
      provider_id: "deepseek",
      display_name: "DeepSeek（深度求索）",
      model_id: "deepseek-chat",
      key_masked: "sk-****7890",
      is_default: true,
      status: "ok",
      last_tested_at: 1000,
      custom_base_url: null,
      created_at: 1000,
      updated_at: 1000,
    };

    vi.mocked(api.aiTestConnection).mockResolvedValue({
      latency_ms: 120,
      model: "deepseek-chat",
    });
    vi.mocked(api.aiSaveConfig).mockResolvedValue(savedRecord);

    const onComplete = vi.fn();
    render(<ModelWizard providers={PROVIDERS} onComplete={onComplete} />);

    // 第 1 步：DeepSeek 默认选中并带新手推荐
    const deepseekCard = screen.getByRole("button", { name: /DeepSeek（深度求索）/ });
    expect(deepseekCard).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("新手推荐")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /下一步：获取 API Key/ }));

    // 第 2 步：输入带空格的 Key 触发一键去空格
    const input = screen.getByLabelText("API Key");
    fireEvent.change(input, { target: { value: "sk-1234 567890" } });
    expect(screen.getByText(/多复制了空格/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "一键去除空格" }));
    expect(input).toHaveValue("sk-1234567890");

    fireEvent.click(screen.getByRole("button", { name: /下一步：选模型并测试/ }));

    // 第 3 步：测试连接并保存
    fireEvent.click(screen.getByRole("button", { name: "测试连接并保存" }));

    await waitFor(() => {
      expect(screen.getByText(/配置成功（响应耗时 120 ms）/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "开始使用" }));
    expect(onComplete).toHaveBeenCalledWith(savedRecord);
  });

  it("shows plain-language balance error with billing link when test fails with 402", async () => {
    vi.mocked(api.aiTestConnection).mockRejectedValue({
      code: "ai.insufficient_balance",
      message: "Insufficient Balance",
      detail: {
        provider_id: "deepseek",
        billing_url: "https://platform.deepseek.com/top_up",
      },
    });

    render(<ModelWizard providers={PROVIDERS} onComplete={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: /下一步：获取 API Key/ }));
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "sk-1234567890abcd" },
    });
    fireEvent.click(screen.getByRole("button", { name: /下一步：选模型并测试/ }));
    fireEvent.click(screen.getByRole("button", { name: "测试连接并保存" }));

    await waitFor(() => {
      expect(screen.getByText(/账户余额不足/)).toBeInTheDocument();
    });

    const billingBtn = screen.getByRole("button", { name: /打开充值页/ });
    fireEvent.click(billingBtn);
    expect(api.openExternalUrl).toHaveBeenCalledWith("https://platform.deepseek.com/top_up");
  });
});
