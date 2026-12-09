import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import * as api from "./lib/api";

describe("App", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders vision and browser fallback when outside Tauri", () => {
    render(<App />);
    expect(screen.getByText("JobFinder · 求职助手")).toBeInTheDocument();
    expect(screen.getByText("帮助人们更快找到更好的工作")).toBeInTheDocument();
    expect(screen.getByText("开发预览模式")).toBeInTheDocument();
  });

  it("shows welcome guide on first launch inside Tauri and lets user skip", async () => {
    vi.spyOn(api, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(api, "aiListProviders").mockResolvedValue([]);
    vi.spyOn(api, "aiListConfigs").mockResolvedValue([]);

    render(<App />);

    await waitFor(() => {
      expect(screen.getByText("欢迎来到 JobFinder · 求职助手")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "先逛逛，稍后配置" }));

    await waitFor(() => {
      expect(screen.getByText("模型配置管理")).toBeInTheDocument();
      expect(screen.getByText(/尚未配置 AI 模型/)).toBeInTheDocument();
    });
  });
});
