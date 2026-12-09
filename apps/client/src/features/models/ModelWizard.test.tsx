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
    requires_base_url: false,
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
    id: "custom_relay",
    name: "第三方 API 中转站（自定义）",
    description: "支持 One-API、New-API、OpenRouter 等中转站",
    group: "custom",
    protocol: "openai_compat",
    base_url: "https://api.openai.com/v1",
    console_url: "https://openrouter.ai/keys",
    billing_url: "https://openrouter.ai/credits",
    key_prefix: null,
    badges: ["支持中转站"],
    needs_overseas_network: false,
    requires_base_url: true,
    order: 50,
    priority: "p0",
    tutorial_steps: ["填写中转站地址与 Key"],
    models: [],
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
    requires_base_url: false,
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

  it("auto-fetches live official models on step 3 and completes 3-step happy path", async () => {
    const savedRecord: api.AiConfigRecord = {
      id: "cfg-1",
      provider_id: "deepseek",
      display_name: "DeepSeek（深度求索）",
      model_id: "deepseek-v3-2-latest",
      key_masked: "sk-****7890",
      is_default: true,
      status: "ok",
      last_tested_at: 1000,
      custom_base_url: null,
      custom_protocol: null,
      created_at: 1000,
      updated_at: 1000,
    };

    vi.mocked(api.aiFetchModels).mockResolvedValue([
      {
        id: "deepseek-v3-2-latest",
        name: "deepseek-v3-2-latest",
        badges: [],
        estimated_cost_hint: null,
        recommended: false,
      },
    ]);
    vi.mocked(api.aiTestConnection).mockResolvedValue({
      latency_ms: 120,
      model: "deepseek-v3-2-latest",
    });
    vi.mocked(api.aiSaveConfig).mockResolvedValue(savedRecord);

    const onComplete = vi.fn();
    render(<ModelWizard providers={PROVIDERS} onComplete={onComplete} />);

    // 第 1 步：DeepSeek 默认选中并带新手推荐
    const deepseekCard = screen.getByRole("button", { name: /DeepSeek（深度求索）/ });
    expect(deepseekCard).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(screen.getByRole("button", { name: /下一步：填写凭证/ }));

    // 第 2 步：输入带空格的 Key 触发一键去空格
    const input = screen.getByLabelText("API Key");
    fireEvent.change(input, { target: { value: "sk-1234 567890" } });
    fireEvent.click(screen.getByRole("button", { name: "一键去除空格" }));
    expect(input).toHaveValue("sk-1234567890");

    fireEvent.click(screen.getByRole("button", { name: /下一步：拉取最新模型列表/ }));

    // 第 3 步自动调用 aiFetchModels 并直接展示实时拉取的模型
    await waitFor(() => {
      expect(api.aiFetchModels).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_id: "deepseek",
          api_key: "sk-1234567890",
        }),
      );
      expect(screen.getByText(/最新可用模型列表（实时拉取，共 1 个）/)).toBeInTheDocument();
      expect(screen.getAllByText("deepseek-v3-2-latest").length).toBeGreaterThan(0);
    });

    fireEvent.click(screen.getByRole("button", { name: "测试连接并保存" }));

    await waitFor(() => {
      expect(screen.getByText(/配置成功（响应耗时 120 ms）/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "开始使用" }));
    expect(onComplete).toHaveBeenCalledWith(savedRecord);
  });

  it("supports third-party API relay with custom Base URL and protocol", async () => {
    vi.mocked(api.aiFetchModels).mockResolvedValue([
      {
        id: "claude-sonnet-4-6",
        name: "Claude Sonnet 4.6",
        badges: [],
        estimated_cost_hint: null,
        recommended: false,
      },
    ]);
    vi.mocked(api.aiTestConnection).mockResolvedValue({
      latency_ms: 95,
      model: "claude-sonnet-4-6",
    });
    vi.mocked(api.aiSaveConfig).mockResolvedValue({
      id: "cfg-relay",
      provider_id: "custom_relay",
      display_name: "中转站（relay.example.com）",
      model_id: "claude-sonnet-4-6",
      key_masked: "sk-****9999",
      is_default: true,
      status: "ok",
      last_tested_at: 1000,
      custom_base_url: "https://relay.example.com/v1",
      custom_protocol: "anthropic",
      created_at: 1000,
      updated_at: 1000,
    });

    render(<ModelWizard providers={PROVIDERS} onComplete={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: /第三方 API 中转站/ }));
    fireEvent.click(screen.getByRole("button", { name: /下一步：填写凭证/ }));

    // 未填 Base URL 时下一步禁用
    const nextBtn = screen.getByRole("button", { name: /下一步：拉取最新模型列表/ });
    expect(nextBtn).toBeDisabled();

    fireEvent.change(screen.getByLabelText(/中转站接口地址/), {
      target: { value: "https://relay.example.com/v1" },
    });
    fireEvent.change(screen.getByLabelText("中转站接口协议"), {
      target: { value: "anthropic" },
    });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "sk-relay-1234569999" },
    });
    expect(nextBtn).not.toBeDisabled();

    fireEvent.click(nextBtn);

    await waitFor(() => {
      expect(api.aiFetchModels).toHaveBeenCalledWith({
        provider_id: "custom_relay",
        api_key: "sk-relay-1234569999",
        config_id: undefined,
        custom_base_url: "https://relay.example.com/v1",
        custom_protocol: "anthropic",
      });
    });

    fireEvent.click(screen.getByRole("button", { name: "测试连接并保存" }));

    await waitFor(() => {
      expect(api.aiSaveConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_id: "custom_relay",
          model_id: "claude-sonnet-4-6",
          custom_base_url: "https://relay.example.com/v1",
          custom_protocol: "anthropic",
        }),
      );
    });
  });

  it("shows plain-language balance error with billing link when test fails with 402", async () => {
    vi.mocked(api.aiFetchModels).mockResolvedValue([
      {
        id: "deepseek-chat",
        name: "deepseek-chat",
        badges: [],
        estimated_cost_hint: null,
        recommended: false,
      },
    ]);
    vi.mocked(api.aiTestConnection).mockRejectedValue({
      code: "ai.insufficient_balance",
      message: "Insufficient Balance",
      detail: {
        provider_id: "deepseek",
        billing_url: "https://platform.deepseek.com/top_up",
      },
    });

    render(<ModelWizard providers={PROVIDERS} onComplete={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: /下一步：填写凭证/ }));
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "sk-1234567890abcd" },
    });
    fireEvent.click(screen.getByRole("button", { name: /下一步：拉取最新模型列表/ }));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "测试连接并保存" })).not.toBeDisabled();
    });

    fireEvent.click(screen.getByRole("button", { name: "测试连接并保存" }));

    await waitFor(() => {
      expect(screen.getByText(/账户余额不足/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: /打开充值页/ }));
    expect(api.openExternalUrl).toHaveBeenCalledWith("https://platform.deepseek.com/top_up");
  });
});
