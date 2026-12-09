# Tasks: `ai-gateway`（M1）

对应计划：[tasks/plan.md](plan.md) · 对应规格：[docs/SPEC-ai-gateway.md](../docs/SPEC-ai-gateway.md)

---

## Task 1: `jf-core` 模型配置领域类型、Key 掩码与仓储端口

**Description:** 在 `jf-core` 中新增 `ai` 模块，定义 `AiConfigRecord`、`ConfigStatus`、`AiConfigRepository` trait 及纯函数 `mask_api_key`，并通过单元测试验证各类 Key 前缀与边界长度的掩码结果。

**Acceptance criteria:**
- [x] `AiConfigRecord`、`ConfigStatus`、`AiConfigRepository` 符合 SPEC 3.1 定义，`jf-core` 仍不引入 `tokio` 或 Tauri
- [x] `mask_api_key` 正确处理空串、≤8 位短 Key、已知前缀（`sk-`、`sk-ant-`、`AIza`、`xai-`）及无前缀长 Key
- [x] 单元测试覆盖全部掩码分支

**Verification:**
- [x] Tests pass: `cargo test -p jf-core`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** None

**Files likely touched:**
- `crates/jf-core/src/ai.rs`
- `crates/jf-core/src/lib.rs`

**Estimated scope:** Small (2 files)

---

## Task 2: `jf-storage` 引入 `rusqlite` 与 `ai_configs` 迁移和仓储实现

**Description:** 在 `jf-storage` 中接入 `rusqlite`（bundled），编写 `0001_ai_configs.sql` 迁移脚本与自动迁移逻辑，实现 `SqliteAiConfigRepository`（增删改查、事务内唯一默认约束、删除默认后自动回退），并用内存 SQLite 完成集成测试。

**Acceptance criteria:**
- [x] 启动时自动执行 `0001_ai_configs.sql`，重复初始化幂等
- [x] `SqliteAiConfigRepository` 正确执行 CRUD；`set_default` 在事务内保证有且仅有一条默认记录；删除默认配置时若还有其他配置则自动将最近更新的一条设为默认
- [x] 表结构与代码绝不存储明文 API Key

**Verification:**
- [x] Tests pass: `cargo test -p jf-storage`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** Task 1

**Files likely touched:**
- `Cargo.toml`
- `crates/jf-storage/Cargo.toml`
- `crates/jf-storage/migrations/0001_ai_configs.sql`
- `crates/jf-storage/src/db.rs`
- `crates/jf-storage/src/ai_config_repo.rs`
- `crates/jf-storage/src/lib.rs`

**Estimated scope:** Medium (5-6 files)

---

## Task 3: `jf-ai` 扩展 `providers.toml` 与统一类型 / 错误模型

**Description:** 扩展 `providers.toml`，为 9 家 P0 服务商（及 P1 服务商）补全通俗简介 `description`、`billing_url`、分步大白话教程 `tutorial_steps`（火山方舟含 `ep-` 提示）及内置推荐模型 `models`（含标签和单次参考费用）；完善 `types.rs`（`ChatRequest`/`ChatResponse`/`ChatChunk`/`ModelOption`/`TestResult`）和 `error.rs`（状态码 + 响应体关键词归一化，确保永不泄露 Key）。

**Acceptance criteria:**
- [x] 9 家 P0 服务商全部包含非空 `description`、`billing_url`（https）、`tutorial_steps` 与至少 1 个 `recommended = true` 的内置模型；DeepSeek 仍排第一
- [x] `AiError::from_http` 精准识别 401/402/404/429/5xx 以及各家余额不足响应体（`insufficient_quota`、`insufficient_balance`、`Arrearage`、`credit balance is too low`、`余额不足`）
- [x] 单元测试验证配置表完整性与错误分类

**Verification:**
- [x] Tests pass: `cargo test -p jf-ai`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** None

**Files likely touched:**
- `crates/jf-ai/Cargo.toml`
- `crates/jf-ai/providers.toml`
- `crates/jf-ai/src/registry.rs`
- `crates/jf-ai/src/types.rs`
- `crates/jf-ai/src/error.rs`
- `crates/jf-ai/src/lib.rs`

**Estimated scope:** Medium (5 files)

---

## Checkpoint 1: Foundation
- [x] `cargo test --workspace` 全部通过
- [x] `cargo clippy --workspace --all-targets -- -D warnings` 0 警告

---

## Task 4: `jf-ai` 实现 `openai_compat` 适配器与 `wiremock` 集成测试

**Description:** 引入 `reqwest`（`rustls-tls`）、`tokio`、`futures-core`/`futures-util` 与 `wiremock`（dev），定义 `AiProvider` trait 与通用 SSE 行解析器，实现 `OpenAiCompatProvider`（`chat`、`chat_stream`、`list_models`、`test_connection`）并编写 `wiremock` 集成测试。

**Acceptance criteria:**
- [x] `OpenAiCompatProvider` 正确发送 `Authorization: Bearer <key>`，支持同步对话、SSE 流式对话（含跨 chunk 分片和 `[DONE]`）、模型列表拉取和极短 `test_connection`（`max_tokens: 16`）
- [x] `wiremock` 测试覆盖正常对话、流式输出、模型列表、401/402/404/429/500、余额不足 body、超时，并断言 `AiError` 输出不含测试 Key
- [x] 构建不依赖 OpenSSL

**Verification:**
- [x] Tests pass: `cargo test -p jf-ai`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** Task 3

**Files likely touched:**
- `Cargo.toml`
- `crates/jf-ai/Cargo.toml`
- `crates/jf-ai/src/provider.rs`
- `crates/jf-ai/src/sse.rs`
- `crates/jf-ai/src/openai_compat.rs`
- `crates/jf-ai/tests/openai_compat_test.rs`

**Estimated scope:** Medium (5 files)

---

## Task 5: `jf-ai` 实现 `anthropic` 与 `gemini` 适配器及工厂

**Description:** 实现 `AnthropicProvider`（`x-api-key` + `anthropic-version`，`/messages` 同步与 SSE 流式，`/models` 回退）与 `GeminiProvider`（`x-goog-api-key` 放 Header、`:generateContent` 与 `:streamGenerateContent?alt=sse`、`/models`），并提供按 `ProviderInfo` 构建 `Arc<dyn AiProvider>` 的统一工厂。

**Acceptance criteria:**
- [x] Anthropic 适配器正确处理 `system` 消息、`max_tokens` 默认值、SSE `content_block_delta` 事件与错误体
- [x] Gemini 适配器把 Key 放 `x-goog-api-key` Header（不出现在 URL），正确解析 `candidates` 文本与 SSE 流、安全拦截 `SAFETY`
- [x] `wiremock` 集成测试覆盖两类协议的正常、流式、模型列表与错误场景

**Verification:**
- [x] Tests pass: `cargo test -p jf-ai`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** Task 4

**Files likely touched:**
- `crates/jf-ai/src/anthropic.rs`
- `crates/jf-ai/src/gemini.rs`
- `crates/jf-ai/src/provider.rs`
- `crates/jf-ai/tests/anthropic_gemini_test.rs`

**Estimated scope:** Medium (4 files)

---

## Task 6: `jf-app` 实现 `AiService` 与集成测试

**Description:** 在 `jf-app` 中实现 `AiService`，协调 `Registry`、`AiConfigRepository` 与 `SecretStore`：支持列出配置、本地 Key 校验、拉取远端模型并与内置推荐合并、测试连接（向导明文 Key 与管理页已存 `config_id` 复测并更新状态）、保存/编辑（不覆盖旧 Key）、设为默认、删除（同步删除 Key）。

**Acceptance criteria:**
- [x] 全部 8 个业务用例行为与 SPEC 3.4 一致，返回稳定结构化错误 `AppErrorPayload { code, message, detail }`
- [x] 新增首条配置自动设为默认；编辑时不传 `api_key` 保留原 Key；删除配置同时清理 `SecretStore`
- [x] 使用内存 SQLite + `InMemorySecretStore` + `wiremock` 完成端到端 Rust 集成测试

**Verification:**
- [x] Tests pass: `cargo test -p jf-app`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** Task 2, Task 5

**Files likely touched:**
- `crates/jf-app/Cargo.toml`
- `crates/jf-app/src/error.rs`
- `crates/jf-app/src/ai_service.rs`
- `crates/jf-app/src/lib.rs`

**Estimated scope:** Medium (4 files)

---

## Checkpoint 2: Core & Gateway
- [x] `cargo test --workspace` 全部通过（含 `jf-core` / `jf-storage` / `jf-ai` / `jf-app` 单元与集成测试）
- [x] `cargo clippy --workspace --all-targets -- -D warnings` 0 警告

---

## Task 7: `src-tauri` 接入系统安全存储、`opener` 插件与 8 个 `ai_*` 命令

**Description:** 在桌面壳层实现 `KeyringSecretStore`（`keyring` crate，服务名 `io.jobfinder.client`，开发期支持环境变量 `JF_DEV_SECRET_STORE=memory` 切换以方便调试），初始化应用数据目录下的 SQLite，接入 `tauri-plugin-opener`（仅放行 `https://`），注册 SPEC 3.4 全部 8 个 Tauri 命令。

**Acceptance criteria:**
- [x] 壳层命令仅转发给 `AppFacade`，不写业务逻辑
- [x] `capabilities/default.json` 遵循最小权限原则，仅放行 `https://` 链接打开
- [x] `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 通过

**Verification:**
- [x] Tests pass: `cargo test --workspace`
- [x] Build succeeds: `cargo clippy --workspace --all-targets -- -D warnings`

**Dependencies:** Task 6

**Files likely touched:**
- `apps/client/src-tauri/Cargo.toml`
- `apps/client/src-tauri/src/secret_store.rs`
- `apps/client/src-tauri/src/lib.rs`
- `apps/client/src-tauri/capabilities/default.json`
- `apps/client/package.json`

**Estimated scope:** Medium (5 files)

---

## Task 8: 前端 API 封装、人话错误映射、欢迎引导与小白三步配置向导

**Description:** 在 `apps/client/src` 中封装 8 个 `ai_*` IPC 调用与 `@tauri-apps/plugin-opener` 打开官网，实现 `ai-errors.ts` 错误码到人话提示与操作按钮映射，实现 `WelcomeGuide`（MC-1）与 `ModelWizard`（MC-2/3/4/5：国内/国外分组且 DeepSeek 第一默认选中、分步教程 + 官网直达 + 剪贴板粘贴 + 本地格式提示、推荐模型 + 刷新列表 + 手动输入 + 测试连接与人话报错）。

**Acceptance criteria:**
- [x] DeepSeek 排首位带「新手推荐」且默认选中；默认界面不暴露 Base URL / Temperature 等专业术语
- [x] 粘贴含空格 Key 提示一键去空格；401 / 402 / 404 / 429 / 网络失败 / 5xx 全部展示人话提示与对应操作按钮
- [x] Vitest 组件测试覆盖欢迎引导、三步流程、测试成功保存与失败报错

**Verification:**
- [x] Tests pass: `pnpm test:web`
- [x] Build succeeds: `pnpm typecheck && pnpm lint:web && pnpm build:web`

**Dependencies:** Task 7

**Files likely touched:**
- `apps/client/src/lib/api.ts`
- `apps/client/src/lib/ai-errors.ts`
- `apps/client/src/features/models/WelcomeGuide.tsx`
- `apps/client/src/features/models/ModelWizard.tsx`
- `apps/client/src/features/models/ModelWizard.test.tsx`

**Estimated scope:** Medium (5 files)

---

## Task 9: 前端模型管理页、主导航整合与全量验收

**Description:** 实现 `ModelSettings`（MC-6：展示已配置模型列表、掩码 Key、状态徽标、默认标识，支持新增、设为默认、复测连接、编辑、二次确认删除及隐私说明），整合 `App.tsx` 响应式导航与首次启动引导逻辑，运行全量 Rust + 前端验证。

**Acceptance criteria:**
- [x] 无已保存配置时显示欢迎引导，跳过后可从导航栏随时进入「模型配置」
- [x] 模型管理页完整支持新增、设为默认、复测、编辑（可不改 Key 只换模型）、删除（二次确认）
- [x] Vitest 测试覆盖模型管理页与首次启动流转；全量 Rust 与前端测试、lint、格式、构建 0 警告通过

**Verification:**
- [x] Tests pass: `cargo test --workspace && pnpm test:web`
- [x] Build succeeds: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && pnpm typecheck && pnpm lint:web && pnpm --filter @jobfinder/client format:check && pnpm build:web`

**Dependencies:** Task 8

**Files likely touched:**
- `apps/client/src/features/models/ModelSettings.tsx`
- `apps/client/src/features/models/ModelSettings.test.tsx`
- `apps/client/src/App.tsx`
- `apps/client/src/App.css`
- `apps/client/src/App.test.tsx`

**Estimated scope:** Medium (5 files)

---

## Checkpoint 3: Complete
- [x] SPEC 第 10 节全部 8 条验收标准达成
- [x] 全部自动化测试、clippy、fmt、typecheck、eslint、prettier、build 通过
- [x] 提交代码并准备人工启动 `pnpm dev` 实测
