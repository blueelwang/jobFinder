import { useEffect, useState } from "react";
import { fetchAppInfo, isTauriRuntime, type AppInfo } from "./lib/api";
import "./App.css";

export function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    fetchAppInfo()
      .then((data) => {
        if (!cancelled) {
          setInfo(data);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="container">
      <header className="hero">
        <h1>JobFinder · 求职助手</h1>
        <p className="vision">帮助人们更快找到更好的工作</p>
        <p className="subtitle">开源（AGPL-3.0）· 自带 API Key · 纯本地运行 · 首期聚焦技术类岗位</p>
      </header>

      {error && (
        <section className="card error" role="alert">
          连接核心层失败：{error}
        </section>
      )}

      {info ? (
        <div className="grid">
          <section className="card">
            <h2>
              核心层已就绪 <span>v{info.version}</span>
            </h2>
            <p className="muted">
              已内置 {info.providers.length} 家 AI 服务商配置（默认推荐{" "}
              <strong>{info.providers[0]?.name}</strong>）
            </p>
            <ul className="list">
              {info.providers
                .filter((p) => p.priority === "p0")
                .map((p) => (
                  <li key={p.id}>
                    <span>{p.name}</span>
                    <span className="badges">
                      {p.badges.map((b) => (
                        <span key={b} className="badge">
                          {b}
                        </span>
                      ))}
                    </span>
                  </li>
                ))}
            </ul>
          </section>

          <section className="card">
            <h2>招聘平台适配器</h2>
            <ul className="list">
              {info.sources.map((s) => (
                <li key={s.id}>
                  <span>{s.name}</span>
                  <span className="badge">{s.enabled_in_mvp ? "MVP 首发" : "v1.0 规划"}</span>
                </li>
              ))}
            </ul>
          </section>
        </div>
      ) : (
        !error && (
          <section className="card">
            <h2>开发预览模式</h2>
            <p className="muted">
              当前在浏览器中运行，未连接到 Tauri 壳层。请使用 <code>pnpm dev</code>{" "}
              启动桌面客户端以调用 Rust 核心层。
            </p>
          </section>
        )
      )}
    </main>
  );
}

export default App;
