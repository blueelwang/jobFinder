import { describe, expect, it } from "vitest";
import { describeKeyHint, localKeyHint, toFriendlyAiError } from "./ai-errors";
import type { ProviderInfo } from "./api";

const deepseek: ProviderInfo = {
  id: "deepseek",
  name: "DeepSeek（深度求索）",
  description: "高性价比",
  group: "domestic",
  protocol: "openai_compat",
  base_url: "https://api.deepseek.com/v1",
  console_url: "https://platform.deepseek.com/api_keys",
  billing_url: "https://platform.deepseek.com/top_up",
  key_prefix: "sk-",
  badges: ["新手推荐"],
  needs_overseas_network: false,
  requires_base_url: false,
  order: 1,
  priority: "p0",
  tutorial_steps: ["step 1"],
  models: [],
};

const openai: ProviderInfo = {
  ...deepseek,
  id: "openai",
  name: "OpenAI（GPT）",
  group: "foreign",
  needs_overseas_network: true,
  billing_url: "https://platform.openai.com/settings/organization/billing/overview",
};

describe("toFriendlyAiError", () => {
  it("maps insufficient balance to billing button", () => {
    const res = toFriendlyAiError(
      { code: "ai.insufficient_balance", message: "HTTP 402" },
      deepseek,
    );
    expect(res.title).toContain("余额不足");
    expect(res.action).toBe("open_billing");
    expect(res.actionUrl).toBe(deepseek.billing_url);
  });

  it("maps auth error to console button", () => {
    const res = toFriendlyAiError({ code: "ai.auth", message: "401" }, deepseek);
    expect(res.title).toContain("API Key");
    expect(res.action).toBe("open_console");
    expect(res.actionUrl).toBe(deepseek.console_url);
  });

  it("suggests switching domestic provider when overseas network fails", () => {
    const res = toFriendlyAiError({ code: "ai.network", message: "connect failed" }, openai);
    expect(res.suggestion).toContain("海外网络");
    expect(res.action).toBe("switch_provider");
  });

  it("maps domestic timeout to retry", () => {
    const res = toFriendlyAiError({ code: "ai.timeout", message: "timeout" }, deepseek);
    expect(res.action).toBe("retry");
  });

  it("maps invalid response to structured format hint instead of connection test error", () => {
    const res = toFriendlyAiError({
      code: "ai.invalid_response",
      message: "structured json parse failed after retry: expected `,` or `]` at line 1 column 8839",
    });
    expect(res.title).toBe("AI 返回结果格式异常");
    expect(res.title).not.toContain("连接测试");
    expect(res.action).toBe("retry");
  });
});

describe("key hints", () => {
  it("detects whitespace and prefix mismatch locally", () => {
    expect(localKeyHint("sk-abc 123", "sk-")).toBe("key.contains_whitespace");
    expect(localKeyHint("abc123", "sk-")).toBe("key.unexpected_prefix");
    expect(localKeyHint("sk-abc123", "sk-")).toBeNull();
  });

  it("formats whitespace hint with trim action", () => {
    const msg = describeKeyHint("key.contains_whitespace", deepseek);
    expect(msg?.canTrim).toBe(true);
    expect(msg?.text).toContain("空格");
  });
});
