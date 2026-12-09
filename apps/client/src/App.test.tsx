import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

describe("App", () => {
  it("renders vision and browser fallback when outside Tauri", () => {
    render(<App />);
    expect(screen.getByText("JobFinder · 求职助手")).toBeInTheDocument();
    expect(screen.getByText("帮助人们更快找到更好的工作")).toBeInTheDocument();
    expect(screen.getByText("开发预览模式")).toBeInTheDocument();
  });
});
