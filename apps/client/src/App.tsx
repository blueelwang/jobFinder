import { useCallback, useEffect, useState } from "react";
import {
  aiListConfigs,
  aiListProviders,
  isTauriRuntime,
  normalizeAppError,
  type AiConfigRecord,
  type ProviderInfo,
} from "./lib/api";
import { WelcomeGuide } from "./features/models/WelcomeGuide";
import { ModelWizard } from "./features/models/ModelWizard";
import { ModelSettings } from "./features/models/ModelSettings";
import "./App.css";

type NavTab = "models" | "jobs" | "resume";
type ModelView = "welcome" | "wizard" | "settings";

export function App() {
  const [tab, setTab] = useState<NavTab>("models");
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [configs, setConfigs] = useState<AiConfigRecord[]>([]);
  const [modelView, setModelView] = useState<ModelView>("settings");
  const [editingConfig, setEditingConfig] = useState<AiConfigRecord | null>(null);
  const [loading, setLoading] = useState<boolean>(isTauriRuntime());
  const [initError, setInitError] = useState<string | null>(null);
  const [skippedWelcome, setSkippedWelcome] = useState<boolean>(false);

  const loadData = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const [provList, cfgList] = await Promise.all([aiListProviders(), aiListConfigs()]);
      setProviders(provList);
      setConfigs(cfgList);
      setInitError(null);
      return cfgList;
    } catch (err) {
      setInitError(normalizeAppError(err).message);
      return undefined;
    }
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    void loadData().then((cfgList) => {
      if (cancelled) {
        return;
      }
      if (cfgList && cfgList.length === 0) {
        setModelView("welcome");
      } else {
        setModelView("settings");
      }
      setLoading(false);
    });
    return () => {
      cancelled = true;
    };
  }, [loadData]);

  const handleWizardComplete = async () => {
    setEditingConfig(null);
    setSkippedWelcome(false);
    await loadData();
    setModelView("settings");
  };

  const hasConfiguredModel = configs.length > 0;

  if (!isTauriRuntime()) {
    return (
      <main className="container">
        <header className="hero">
          <h1>JobFinder · 求职助手</h1>
          <p className="vision">帮助人们更快找到更好的工作</p>
          <p className="subtitle">
            开源（AGPL-3.0）· 自带 API Key · 纯本地运行 · 首期聚焦技术类岗位
          </p>
        </header>
        <section className="card">
          <h2>开发预览模式</h2>
          <p className="muted">
            当前在浏览器中运行，未连接到 Tauri 壳层。请使用 <code>pnpm dev</code>{" "}
            启动桌面客户端以体验完整模型配置与本地存储。
          </p>
        </section>
      </main>
    );
  }

  return (
    <div className="app-shell">
      <aside className="sidebar" aria-label="主导航">
        <div className="brand">
          <strong>JobFinder</strong>
          <span>求职助手</span>
        </div>
        <nav className="nav-list">
          <button
            type="button"
            className={`nav-item ${tab === "models" ? "active" : ""}`}
            onClick={() => {
              setTab("models");
              if (modelView === "welcome" && skippedWelcome) {
                setModelView("settings");
              }
            }}
          >
            ⚙️ 模型配置
          </button>
          <button
            type="button"
            className={`nav-item ${tab === "resume" ? "active" : ""}`}
            onClick={() => setTab("resume")}
          >
            📝 简历分析
          </button>
          <button
            type="button"
            className={`nav-item ${tab === "jobs" ? "active" : ""}`}
            onClick={() => setTab("jobs")}
          >
            🔍 职位列表
          </button>
        </nav>
      </aside>

      <main className="main-content">
        {!loading && !hasConfiguredModel && skippedWelcome && modelView !== "wizard" && (
          <div className="setup-banner" role="status">
            <span>尚未配置 AI 模型，非 AI 功能可正常浏览；配置后即可开启简历诊断与岗位分析。</span>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              onClick={() => {
                setTab("models");
                setEditingConfig(null);
                setModelView("wizard");
              }}
            >
              立即配置
            </button>
          </div>
        )}

        {initError && (
          <section className="card result-card error" role="alert">
            连接本地核心层失败：{initError}
          </section>
        )}

        {loading ? (
          <div className="card">正在加载本地配置...</div>
        ) : tab === "models" ? (
          modelView === "welcome" ? (
            <WelcomeGuide
              onStartWizard={() => {
                setEditingConfig(null);
                setModelView("wizard");
              }}
              onSkip={() => {
                setSkippedWelcome(true);
                setModelView("settings");
              }}
            />
          ) : modelView === "wizard" ? (
            <ModelWizard
              providers={providers}
              editingConfig={editingConfig}
              onComplete={() => void handleWizardComplete()}
              onCancel={() => {
                setEditingConfig(null);
                setModelView(hasConfiguredModel || skippedWelcome ? "settings" : "welcome");
              }}
            />
          ) : (
            <ModelSettings
              providers={providers}
              configs={configs}
              onConfigsChange={setConfigs}
              onRefresh={async () => {
                await loadData();
              }}
              onAddNew={() => {
                setEditingConfig(null);
                setModelView("wizard");
              }}
              onEdit={(cfg) => {
                setEditingConfig(cfg);
                setModelView("wizard");
              }}
            />
          )
        ) : tab === "resume" ? (
          <section className="card empty-state">
            <h2>📝 简历档案与分析（M1 下一模块）</h2>
            <p className="muted">
              即将支持导入 PDF / Word / 文本简历、AI 结构化解析、简历打分与逐条改写建议。
            </p>
          </section>
        ) : (
          <section className="card empty-state">
            <h2>🔍 职位列表（M2 规划中）</h2>
            <p className="muted">
              即将支持登录 BOSS 直聘并拉取最匹配的技术类岗位，按规则匹配分排序并支持 AI 匹配度分析。
            </p>
          </section>
        )}
      </main>
    </div>
  );
}

export default App;
