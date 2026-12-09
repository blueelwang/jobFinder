# Implementation Plan: `ai-gateway`（M1）

## Overview

基于已审批的 [docs/SPEC-ai-gateway.md](../docs/SPEC-ai-gateway.md)，实现 JobFinder 的 AI 网关与面向小白的模型配置体验：覆盖 `jf-core` 配置模型与掩码、`jf-storage` SQLite 持久化、`jf-ai` 三类协议适配器（`openai_compat` / `anthropic` / `gemini`）与完整服务商教程/模型清单、`jf-app` 配置与测试编排服务、`apps/client/src-tauri` 系统钥匙串与 Tauri IPC，以及 React 三步向导与模型管理页。

## Architecture Decisions

1. **依赖方向不变**：`jf-core` 保持纯 Rust（不引入 `tokio` / Tauri），仅定义 `AiConfigRecord`、`ConfigStatus`、`mask_api_key`、`AiConfigRepository`；`jf-storage` 实现 `AiConfigRepository`；`jf-ai` 实现三类 HTTP/SSE 协议适配器；`jf-app` 编排 `AiService` 并作为壳层唯一入口。
2. **安全隔离**：明文 API Key 仅经 `SecretStore` 读写（`ai_key:<config_id>`），SQLite 只存掩码 `key_masked`；`AiError` 的 `Display`/`Debug` 严禁包含 Key 原文。
3. **测试优先（TDD）**：每项任务先写失败测试（单元 / `wiremock` / 内存 SQLite / Vitest）再写实现；自动化测试绝不访问真实网络或本机真实钥匙串。
4. **国内镜像友好**：首次引入 `reqwest` / `tokio` / `rusqlite` / `keyring` / `wiremock` 时继续通过国内镜像拉取依赖，确保快速稳定。

## Dependency Graph

```
Task 1: jf-core (AiConfigRecord, mask_api_key, AiConfigRepository)
   ├── Task 2: jf-storage (rusqlite + 0001_ai_configs.sql + SqliteAiConfigRepository)
   └── Task 3: jf-ai (providers.toml 扩展 + types + error + provider 工厂)
          ├── Task 4: jf-ai OpenAI 兼容协议适配器 (chat / stream / models / test + wiremock)
          └── Task 5: jf-ai Anthropic & Gemini 协议适配器 (chat / stream / models / test + wiremock)
                 └── Task 6: jf-app (AiService: CRUD / test / fetch_models + InMemorySecretStore 测试)
                        └── Task 7: src-tauri (KeyringSecretStore + 8 个 ai_* 命令 + opener 插件)
                               ├── Task 8: 前端 api + ai-errors 人话映射 + WelcomeGuide + ModelWizard（3 步向导）
                               └── Task 9: 前端 ModelSettings（模型管理页）+ 导航整合 + 端到端冒烟检查
```

## Task List

详细任务定义与验收标准见 [tasks/todo.md](todo.md)。

### Phase 1: 核心模型、存储与服务商配置
- [x] Task 1: `jf-core` 模型配置领域类型、Key 掩码与仓储端口
- [x] Task 2: `jf-storage` 引入 `rusqlite` 与 `ai_configs` 迁移和仓储实现
- [x] Task 3: `jf-ai` 扩展 `providers.toml`（教程、充值页、内置模型）与统一错误/类型定义

### Checkpoint 1: Foundation
- [x] `cargo test --workspace` 与 `cargo clippy --workspace --all-targets -- -D warnings` 全部通过

### Phase 2: 三类 AI 协议适配器与门面服务
- [x] Task 4: `jf-ai` 实现 `openai_compat` 适配器（对话、SSE 流式、模型列表、测试连接）与 `wiremock` 测试
- [x] Task 5: `jf-ai` 实现 `anthropic` 与 `gemini` 适配器及 `wiremock` 测试
- [x] Task 6: `jf-app` 实现 `AiService`（配置 CRUD、原子默认切换、测试更新状态、Key 安全隔离）与集成测试

### Checkpoint 2: Core & Gateway
- [x] 全部 3 类协议、9 家 P0 服务商工厂构造、错误体归类与 `AiService` 集成测试全部通过

### Phase 3: Tauri 壳层与小白友好 UI
- [x] Task 7: `src-tauri` 实现 `KeyringSecretStore`、接入 `tauri-plugin-opener` 与 8 个 `ai_*` IPC 命令
- [x] Task 8: 前端实现 API 封装、人话错误映射、首次启动欢迎页（MC-1）与三步配置向导（MC-2/3/4/5）
- [x] Task 9: 前端实现模型管理页（MC-6）、应用导航整合与全量验证

### Checkpoint 3: Complete
- [x] SPEC 全部 8 条验收标准通过，Rust 与前端测试、lint、格式、构建全部 0 警告通过

## Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| `rusqlite`（bundled）或 `keyring` 在 macOS 上编译/签名异常 | High | 在 Task 2 和 Task 7 尽早编译验证；dev 构建支持通过环境变量切换文件/内存 SecretStore 避开频繁钥匙串弹窗 |
| 不同 OpenAI 兼容服务商的余额不足 / 模型不存在错误体格式不一致 | Medium | 在 `jf-ai::error` 中覆盖 HTTP 状态码 + 常见关键词（`insufficient_quota`、`insufficient_balance`、`Arrearage`、`credit balance is too low`、`余额不足`），并用 `wiremock` 逐一固化单测 |
| SSE 流式分片跨 TCP chunk 拆分导致 JSON 解析失败 | Medium | 实现按行缓冲的 SSE 解析器并针对半包/多包/空行/`[DONE]` 编写单元测试 |
| `tauri-plugin-opener` 权限过宽 | Medium | capability 中限制只允许打开 `https://` URL |

## Open Questions

无阻断项；SPEC 第 11 节 3 项建议已随审批一并采用（主流稳定内置模型 + 火山方舟 `ep-` 提示 + 正式版强制系统钥匙串 / 开发期可选环境变量切换）。
