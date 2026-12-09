import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ModelSettings } from "./ModelSettings";
import * as api from "../../lib/api";

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    aiSetDefaultConfig: vi.fn(),
    aiDeleteConfig: vi.fn(),
    aiTestConnection: vi.fn(),
  };
});

const CONFIGS: api.AiConfigRecord[] = [
  {
    id: "c1",
    provider_id: "deepseek",
    display_name: "DeepSeek（深度求索）",
    model_id: "deepseek-chat",
    key_masked: "sk-****1111",
    is_default: true,
    status: "ok",
    last_tested_at: 100,
    custom_base_url: null,
    custom_protocol: null,
    created_at: 100,
    updated_at: 100,
  },
  {
    id: "c2",
    provider_id: "bailian",
    display_name: "阿里云百炼（通义千问）",
    model_id: "qwen-plus",
    key_masked: "sk-****2222",
    is_default: false,
    status: "untested",
    last_tested_at: null,
    custom_base_url: null,
    custom_protocol: null,
    created_at: 200,
    updated_at: 200,
  },
];

describe("ModelSettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders masked keys, allows switching default and confirming deletion", async () => {
    const switched = [
      { ...CONFIGS[1], is_default: true },
      { ...CONFIGS[0], is_default: false },
    ];
    vi.mocked(api.aiSetDefaultConfig).mockResolvedValue(switched);
    vi.mocked(api.aiDeleteConfig).mockResolvedValue([CONFIGS[1]]);

    const onConfigsChange = vi.fn();
    render(
      <ModelSettings
        providers={[]}
        configs={CONFIGS}
        onConfigsChange={onConfigsChange}
        onRefresh={vi.fn().mockResolvedValue(undefined)}
        onAddNew={vi.fn()}
        onEdit={vi.fn()}
      />,
    );

    expect(screen.getByText("sk-****1111")).toBeInTheDocument();
    expect(screen.getByText("sk-****2222")).toBeInTheDocument();

    // 设为默认
    fireEvent.click(screen.getByRole("button", { name: "设为默认" }));
    await waitFor(() => {
      expect(api.aiSetDefaultConfig).toHaveBeenCalledWith("c2");
      expect(onConfigsChange).toHaveBeenCalledWith(switched);
    });

    // 二次确认删除
    const deleteButtons = screen.getAllByRole("button", { name: "删除" });
    fireEvent.click(deleteButtons[0]);
    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));
    await waitFor(() => {
      expect(api.aiDeleteConfig).toHaveBeenCalledWith("c1");
    });
  });
});
