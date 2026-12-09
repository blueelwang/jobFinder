# Spec: `ai-gateway`（AI 网关与模型配置）

| 项目 | 内容 |
|---|---|
| 模块 id | `ai-gateway`（对应 [PRD 能力地图](PRD.md#3-能力地图capability-map)） |
| 所属里程碑 | M1（MVP） |
| 文档状态 | 已审批（2026-12-09） |
| 关联文档 | [PRD v0.3](PRD.md#41-模型配置ai-gateway) · [技术方案](ARCHITECTURE.md#6-ai-网关jf-ai) |
| 更新日期 | 2026-12-09 |

---

## 前置假设（请确认，如有偏差请直接指出）

1. **配置实体与多配置**：同一家服务商允许用户保存多个配置（例如两套 Key 或不同模型），每条配置有独立 `config_id`（UUID）；首条保存的配置自动设为默认。
2. **持久化起点**：M1 需要本地持久化已保存的模型配置，因此本模块会同步在 `jf-storage` 中引入 `rusqlite`（bundled）和首份迁移脚本 `0001_ai_configs.sql`。
3. **API Key 存储**：macOS / Windows / Linux 桌面壳使用 `keyring` crate 写入系统安全存储；单元测试和开发调试可用内存实现 `InMemorySecretStore` 注入。
4. **剪贴板读取时机**：为避免触发 macOS 剪贴板隐私提示骚扰，**不**在后台轮询剪贴板，仅在用户进入向导第 2 步聚焦输入框或点击「从剪贴板粘贴」按钮时检测并提示。
5. **图文教程资源**：首版教程采用内置结构化分步图文（文字步骤 + 关键按钮高亮指引，存放在 `providers.toml` 或内置资源中），不依赖外链图床，确保离线可读且无防盗链问题。
6. **打开外部网页**：通过 `tauri-plugin-opener` 仅允许打开 `https://` 链接，用于在系统默认浏览器中直达服务商官网 Key 管理页和充值页。
7. **流式协议**：本模块先实现同步 `chat` + 流式 `chat_stream`（供后续 `job-insight`、`resume-review` 使用）；向导中的「测试连接」走非流式极短请求（`max_tokens: 16`），以尽量降低费用与延迟。

---

## 1. Objective（目标与范围）

让**无技术背景的求职者**能在 3 分钟内通过应用内引导完成 AI 模型配置，并为上层所有 AI 功能（`profile` 简历解析、`resume-review`、`job-insight`、`skill-map`、`skill-quiz`）提供统一、可测试、可流式输出的多服务商调用网关。

### 1.1 M1 范围内（P0，对应 PRD MC-1 ~ MC-7）

| 需求 | 目标行为 |
|---|---|
| MC-1 | 未配置任何默认模型时，启动页展示欢迎引导（进入配置向导 / 稍后配置）；跳过后不影响非 AI 功能 |
| MC-2 | 向导第 1 步「选服务商」：国内、国外两组卡片（国内在前），DeepSeek 排第 1、带「新手推荐」标签并默认选中；每张卡片含简介、标签（含「需要海外网络」提示） |
| MC-3 | 向导第 2 步「填写 API Key」：分步获取教程、「打开官网」直达按钮、粘贴按钮与疑似 Key 本地格式提示（空值 / 含空格 / 前缀不符） |
| MC-4 | 向导第 3 步「选模型」：展示内置推荐模型（通俗标签 + 参考单次费用），默认选中推荐模型；支持点击「刷新列表」从服务商接口拉取最新可用模型，也支持折叠区手动输入模型 ID |
| MC-5 | 「测试连接」：发送极短请求验证 Key 与模型可用；成功展示「配置成功」并允许一键保存完成；失败展示人话提示与可执行操作按钮（如「打开充值页」「重新检查 Key」） |
| MC-6 | 「模型管理页」：展示已配置列表、掩码 Key、当前默认标记、最近检测状态（正常 / 失效 / 余额不足 / 未测试）；支持新增、设为默认、测试连接、编辑（含更换 Key 或模型）、删除 |
| MC-7 | API Key 只存 `SecretStore`，绝不写入 SQLite、日志或前端持久存储；前端任何时刻只收到掩码（如 `sk-****abcd`） |
| 网关能力 | 3 类协议适配器（`openai_compat`、`anthropic`、`gemini`）完整支持 `chat`、`chat_stream`、`list_models`、`test_connection`；覆盖 PRD 4.1.1 全部 9 家 P0 服务商（国内 5 + 国外 4） |

### 1.2 明确不在 M1 范围内（后续迭代）

- MC-8 按功能分配不同模型（P1）
- MC-9 备用模型自动故障转移（P1）
- MC-10 用量与估算费用统计面板（P1；但 `ChatResponse` 会预先返回 `Usage { prompt_tokens, completion_tokens }`）
- MC-11 独立代理设置页（P1；M1 跟随系统代理）
- MC-12 高级参数面板（自定义 Base URL / Temperature / Timeout，P1；数据模型预留字段）
- MC-13 自定义服务商 / 本地 Ollama（P2）
- 提示词模板引擎与缓存层（随 `profile` / `resume-review` 在 M1 后半段引入）

---

## 2. Tech Stack（本模块新增依赖）

| Crate / 包 | 用途 | 位置 | 约束 |
|---|---|---|---|
| `reqwest`（`rustls-tls`, `json`, `stream`） | HTTP / SSE 请求 | `jf-ai` | 禁用 `default-features` 中的 OpenSSL，保证跨平台可编译 |
| `tokio`（`rt`, `time`, `macros`） | 异步与超时控制 | `jf-ai`、`jf-app` | `jf-core` 不引入 `tokio` |
| `futures-core` / `futures-util` | `BoxStream` 流式抽象 | `jf-core`、`jf-ai` | |
| `uuid`（`v4`） | 配置 `config_id` 生成 | `jf-app` | |
| `rusqlite`（`bundled`） | SQLite 存储 `ai_configs` | `jf-storage` | 全平台内置 SQLite |
| `keyring`（`apple-native`, `windows-native`） | 桌面端安全存储 | `apps/client/src-tauri` | 仅壳层依赖，不进入核心 crate |
| `tauri-plugin-opener` | 打开服务商官网 / 充值页 | `apps/client/src-tauri` | 仅放行 `https://` |
| `wiremock`（dev-dep） | 模拟各服务商 HTTP 响应与错误码 | `jf-ai` | 自动化测试不访问真实网络 |

---

## 3. 接口与数据契约

### 3.1 `jf-core` 新增端口与类型

#### 端口：`AiConfigRepository`（持久化配置元数据，不含明文 Key）

```rust
pub struct AiConfigRecord {
    pub id: String,                     // UUID
    pub provider_id: String,            // 对应 providers.toml 的 id，如 "deepseek"
    pub display_name: String,           // 默认为服务商名，用户可改
    pub model_id: String,               // 如 "deepseek-chat"
    pub key_masked: String,             // 如 "sk-****abcd"（保存时计算，便于离线展示）
    pub is_default: bool,
    pub status: ConfigStatus,           // Untested | Ok | AuthFailed | InsufficientBalance | Error
    pub last_tested_at: Option<i64>,    // Unix 秒
    pub custom_base_url: Option<String>,// 预留给 P1 MC-12
    pub created_at: i64,
    pub updated_at: i64,
}
```

#### 秘钥引用规则（`SecretStore`）

- Key 名称固定为：`ai_key:<config_id>`
- 服务标识（macOS 钥匙串 service）：`io.jobfinder.client`
- 掩码规则 `mask_api_key(raw: &str) -> String`（纯函数）：
  - 长度 ≤ 8：返回 `"****"`
  - 存在 `prefix`（如 `sk-`、`sk-ant-`、`AIza`、`xai-`）且剩余部分 > 4：`<prefix>****<后4位>`
  - 其他：`<前3位>****<后4位>`

### 3.2 `jf-ai` 核心契约

#### 协议适配器 `AiProvider`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role, // System | User | Assistant
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub json_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
    pub model: String,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatChunk {
    pub delta: String,
    pub done: bool,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub badges: Vec<String>,               // 如 ["新手推荐", "便宜", "中文强"]
    pub estimated_cost_hint: Option<String>,// 如 "分析一次简历约 ¥0.01（仅供参考）"
    pub recommended: bool,
}

#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError>;
    fn chat_stream(&self, req: ChatRequest) -> BoxStream<'static, Result<ChatChunk, AiError>>;
    async fn list_models(&self) -> Result<Vec<ModelOption>, AiError>;
    async fn test_connection(&self, model: &str) -> Result<TestResult, AiError>;
}
```

#### 三类协议实现细节

| 协议 | 鉴权方式 | 对话端点 | 模型列表端点 |
|---|---|---|---|
| `openai_compat` | `Authorization: Bearer <key>` | `POST {base_url}/chat/completions`（流式 `stream: true`，SSE `data: {...}`） | `GET {base_url}/models` |
| `anthropic` | `x-api-key: <key>` + `anthropic-version: 2023-06-01` | `POST {base_url}/messages`（`max_tokens` 必填，默认 1024；流式 `stream: true`） | `GET {base_url}/models`（失败时回退内置推荐列表） |
| `gemini` | `x-goog-api-key: <key>`（放 Header，不拼 URL，防日志泄露） | `POST {base_url}/models/{model}:generateContent` / `:streamGenerateContent?alt=sse` | `GET {base_url}/models` |

#### 错误映射（含服务商响应体细化）

除 HTTP 状态码映射外，适配器检查响应体常见关键词以精准归类：

| 条件 | `AiErrorKind` | `code` |
|---|---|---|
| HTTP 402，或响应体含 `insufficient_quota` / `insufficient_balance` / `Arrearage` / `credit balance is too low` / `余额不足` | `InsufficientBalance` | `ai.insufficient_balance` |
| HTTP 401 / 403（非上述余额错误），或 `invalid_api_key` / `authentication_error` | `Auth` | `ai.auth` |
| HTTP 404，或 `model_not_found` / `does not exist` | `ModelNotFound` | `ai.model_not_found` |
| HTTP 429，或 `rate_limit` | `RateLimited` | `ai.rate_limited` |
| 连接超时 / 读超时 | `Timeout` | `ai.timeout` |
| DNS / TLS / TCP 连接失败 | `Network` | `ai.network` |
| HTTP 5xx | `ServerError` | `ai.server_error` |
| 安全拦截（`content_filter` / `SAFETY`） | `ContentFiltered` | `ai.content_filtered` |
| JSON 无法解析或响应缺少正文 | `InvalidResponse` | `ai.invalid_response` |

> **安全铁律**：`AiError` 的 `Display` 与 `Debug` 输出绝不包含 API Key 原文。

#### `providers.toml` 扩展字段

在现有字段基础上补充向导展示所需内容（全部内置，无外部依赖）：

- `description`: 一句话通俗介绍（如 `"国产高性价比模型，充值门槛低，适合第一次配置"`）
- `billing_url`: 充值页链接（余额不足报错时给「打开充值页」按钮用）
- `tutorial_steps`: 字符串数组，3–4 步大白话指引（注册 → 充值/领额度 → 创建 Key → 复制回来）
- `[[provider.models]]`: 每家 P0 服务商内置 2–3 个推荐模型，包含 `id`、`name`、`badges`、`estimated_cost_hint`、`recommended`

### 3.3 存储表结构（`crates/jf-storage/migrations/0001_ai_configs.sql`）

```sql
CREATE TABLE IF NOT EXISTS ai_configs (
    id TEXT PRIMARY KEY NOT NULL,
    provider_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    model_id TEXT NOT NULL,
    key_masked TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'untested',
    last_tested_at INTEGER,
    custom_base_url TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_ai_configs_single_default
    ON ai_configs(is_default)
    WHERE is_default = 1;
```

### 3.4 Tauri IPC 命令契约（`jf-app` 门面 + `src-tauri` 转发）

所有失败响应统一返回结构 `{ code: string, message: string, detail?: { provider_id?: string, billing_url?: string, console_url?: string, needs_overseas_network?: boolean } }`：

| 命令名 | 入参 | 返回值 | 说明 |
|---|---|---|---|
| `ai_list_providers` | 无 | `ProviderInfo[]` | 返回内置服务商（含教程、推荐模型），DeepSeek 第一 |
| `ai_list_configs` | 无 | `AiConfigRecord[]` | 返回用户已保存的配置列表（仅含掩码 Key） |
| `ai_validate_key_format` | `{ provider_id, api_key }` | `{ hint: string \| null }` | 本地格式提示（不联网） |
| `ai_fetch_models` | `{ provider_id, api_key?, config_id? }` | `ModelOption[]` | 实时拉取远端模型并与内置推荐合并；拉取失败返回明确错误码，UI 保留内置列表 |
| `ai_test_connection` | `{ provider_id, model_id, api_key?, config_id? }` | `{ latency_ms: number, model: string }` | 向导中传 `api_key`；管理页复测传 `config_id`（后端从 `SecretStore` 取 Key 并顺带更新 `status` 和 `last_tested_at`） |
| `ai_save_config` | `{ id?, provider_id, display_name?, model_id, api_key?, set_default? }` | `AiConfigRecord` | 新增必须提供 `api_key`；编辑时 `api_key` 为空则保留原 Key。原子写入 `SecretStore` + SQLite |
| `ai_set_default_config` | `{ config_id }` | `AiConfigRecord[]` | 切换默认配置（事务内更新） |
| `ai_delete_config` | `{ config_id }` | `AiConfigRecord[]` | 同时删除 SQLite 记录与 `SecretStore` 中的 Key；若删除的是默认配置且仍有其他配置，自动将最近更新的一条设为默认 |

---

## 4. UI / UX 规格（`apps/client/src`）

### 4.1 信息架构与导航

- 首次启动且 `ai_list_configs()` 为空：展示**欢迎引导页**（MC-1），主按钮「3 分钟配置 AI 模型」进入向导，次按钮「先逛逛，稍后配置」进入主工作台并在顶部展示轻提示条。
- 左侧（桌面）/ 底部（移动端预留响应式断点）导航栏包含：「模型配置」（及后续的职位列表、简历分析等占位入口）。

### 4.2 小白三步配置向导（`ModelWizard`）

1. **第 1 步 · 选择 AI 服务商（MC-2）**
   - 分「国内服务商（推荐，直接可用）」与「国外服务商（需要海外网络）」两区；国内在前。
   - **DeepSeek 排在第一位，带「新手推荐」徽标且默认选中**。
   - 点击「下一步」进入第 2 步。
2. **第 2 步 · 获取并粘贴 API Key（MC-3）**
   - 左侧/上方：分步大白话教程（1 → 2 → 3 → 4）+ 醒目按钮「去官网获取 API Key」（调系统浏览器打开 `console_url`）。
   - 右侧/下方：密码形态输入框（带显示/隐藏切换）+「从剪贴板粘贴」按钮。
   - 实时本地提示（温和提示，不阻断）：例如「看起来多了空格，要不要帮你去掉？」（提供一键去空格）、「DeepSeek 的 Key 通常以 `sk-` 开头，请确认是否复制完整」。
3. **第 3 步 · 选择模型并测试（MC-4、MC-5）**
   - 展示内置推荐模型卡片（名称、通俗标签如「效果好 / 便宜 / 速度快」、参考费用「分析一次简历约 ¥0.0x（仅供参考）」），**默认已选中推荐模型**。
   - 底部折叠区域：「换其他模型（可选）」——包含「刷新官网最新列表」按钮和手动输入模型名框。
   - 主按钮「测试连接并保存」：
     - 发送极短测试请求，按钮显示加载态。
     - **成功**：显示「配置成功（耗时 xxx ms）」，自动保存并设为默认，展示「开始使用」。
     - **失败**：弹出清晰卡片，按错误码映射为人话提示 + 对应操作按钮（见 PRD 4.1 错误对照表，例如 `ai.insufficient_balance` 显示「去官网充值」；国外服务商遇到 `ai.network`/`ai.timeout` 提示「该服务在国内可能需要海外网络，可改选 DeepSeek 等国内服务商」并提供「换一家服务商」按钮）。

### 4.3 模型管理页（`ModelSettings`，MC-6）

- 列表展示已保存的配置：服务商名称、模型名、掩码 Key（`sk-****abcd`）、状态徽标（正常 / 失效 / 余额不足 / 未测试）、默认标识。
- 操作：「添加模型」（打开向导）、「设为默认」、「测试连接」、「编辑」、「删除」（带二次确认）。
- 隐私说明角标：「你的 API Key 仅保存在本机系统钥匙串中，不会上传到任何第三方服务器。」

---

## 5. Commands（开发与验证命令）

```bash
# Rust
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

# Frontend
pnpm typecheck
pnpm lint:web
pnpm --filter @jobfinder/client format:check
pnpm test:web
pnpm build:web

# Desktop dev
pnpm dev
```

---

## 6. Project Structure（本模块涉及文件）

```
crates/
├── jf-core/src/
│   ├── ai.rs                  # AiConfigRecord、ConfigStatus、mask_api_key、AiConfigRepository trait
│   └── ports.rs               # SecretStore（已有）
├── jf-ai/
│   ├── providers.toml         # 补充 description、billing_url、tutorial_steps、内置 models
│   └── src/
│       ├── types.rs           # ChatRequest/Response/Chunk、ModelOption、TestResult
│       ├── provider.rs        # AiProvider trait 与工厂（按 Protocol 构建）
│       ├── openai_compat.rs   # OpenAI 兼容协议实现（含 SSE 流式）
│       ├── anthropic.rs       # Anthropic 协议实现（含 SSE 流式）
│       ├── gemini.rs          # Gemini 协议实现（含 SSE 流式）
│       └── error.rs           # AiError + 状态码/响应体错误归一化
├── jf-storage/
│   ├── migrations/0001_ai_configs.sql
│   └── src/
│       ├── db.rs              # SQLite 初始化与自动迁移
│       └── ai_config_repo.rs  # AiConfigRepository 的 SQLite 实现
└── jf-app/src/
    ├── ai_service.rs          # 配置增删改查、测试连接、协调 SecretStore 与 Repo
    └── lib.rs                 # AppFacade 注入 Repo + SecretStore
apps/client/
├── src-tauri/src/
│   ├── secret_store.rs        # KeyringSecretStore（keyring crate）
│   └── lib.rs                 # 注册 8 个 ai_* 命令与 tauri-plugin-opener
└── src/
    ├── lib/ai-errors.ts       # 错误码 → 人话提示与操作按钮映射
    ├── features/models/
    │   ├── WelcomeGuide.tsx   # MC-1 首次启动引导
    │   ├── ModelWizard.tsx    # MC-2/3/4/5 三步向导
    │   └── ModelSettings.tsx  # MC-6 模型管理页
    └── App.tsx
```

---

## 7. Code Style（代码风格示例）

Rust 侧统一用强类型错误枚举映射，不在业务逻辑中拼接面向用户的中文文案；中文人话提示集中在前端映射表中，便于维护和后续国际化。

```rust
// crates/jf-ai/src/error.rs — 错误信息永不包含 API Key
#[derive(Debug, thiserror::Error)]
#[error("{kind:?}: {detail}")]
pub struct AiError {
    pub kind: AiErrorKind,
    pub detail: String,
    pub status: Option<u16>,
}

impl AiError {
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}
```

```ts
// apps/client/src/lib/ai-errors.ts — 前端统一把稳定错误码翻译成人话
export interface FriendlyError {
  title: string;
  suggestion: string;
  action?: "open_billing" | "open_console" | "switch_provider" | "retry";
}
```

---

## 8. Testing Strategy（测试策略）

| 层级 | 测试对象 | 方式与工具 | 要求 |
|---|---|---|---|
| Rust 单元 | `mask_api_key`、`providers.toml` 校验（含推荐模型与 URL 校验）、错误体归类、SSE 分片解析 | `cargo test` | 覆盖空串、超短 Key、各前缀、非法 TOML、所有错误分支 |
| Rust 集成（HTTP） | `openai_compat`、`anthropic`、`gemini` 三个适配器 | `wiremock` 本地 mock 服务 | 覆盖正常对话、SSE 流式对话、`list_models`、`test_connection`、401/402/404/429/500、余额不足响应体、超时、验证请求头中 Key 格式且绝不出现在错误文本中 |
| Rust 集成（存储） | `SqliteAiConfigRepository` + 迁移 | 临时文件 / 内存 SQLite | 覆盖 CRUD、单默认索引约束、删默认自动回退 |
| Rust 集成（门面） | `AiService` | `InMemorySecretStore` + 内存 SQLite + `wiremock` | 覆盖新增/编辑不覆盖 Key/删除同步清理 SecretStore/复测更新状态 |
| 前端组件 | `WelcomeGuide`、`ModelWizard`、`ModelSettings`、`ai-errors` | Vitest + Testing Library（mock Tauri `invoke`） | 覆盖：DeepSeek 默认排第一选中、粘贴去空格提示、测试成功保存、401/402/网络失败人话提示与按钮渲染、管理页设为默认与删除 |

**原则**：自动化测试禁止向真实 AI 服务商发网络请求，禁止读写本机真实钥匙串。

---

## 9. Boundaries（开发边界）

- **Always（始终）**：
  - 所有改动通过 `cargo fmt --check`、`cargo test --workspace`、`cargo clippy -- -D warnings` 及前端 `typecheck / lint / format:check / test / build`。
  - API Key 仅通过 `SecretStore` 读写，日志与错误字符串中严禁出现 Key。
  - 新增依赖不引入 OpenSSL 等难以交叉编译的 C 系统库。
- **Ask first（先确认）**：
  - 在 `providers.toml` 中增删服务商或调整默认推荐模型。
  - 修改 `0001_ai_configs.sql` 表结构或新增 Tauri 插件权限。
- **Never（禁止）**：
  - 将明文 API Key 存入 SQLite、localStorage 或日志文件。
  - 在 `jf-core` 中引入 Tauri 或 `tokio` 依赖。
  - 在 Tauri 命令层编写业务逻辑。
  - 在代码中硬编码真实 API Key。

---

## 10. Success Criteria（验收标准）

- [ ] 首次启动且无已保存配置时，进入欢迎引导；点击跳过后可进入主界面，再次可从导航栏进入「模型配置」。
- [ ] 配置向导第 1 步按「国内 → 国外」展示全部 9 家 P0 服务商，DeepSeek 排第 1、带「新手推荐」并默认选中。
- [ ] 配置向导第 2 步展示分步教程、可调用系统浏览器打开官网、支持剪贴板粘贴与本地格式提示（空格 / 前缀）。
- [ ] 配置向导第 3 步默认选中推荐模型，展示通俗标签与参考单次费用；支持刷新远端模型列表与手动输入模型名。
- [ ] 「测试连接」针对三类协议（`openai_compat`、`anthropic`、`gemini`）在 `wiremock` 集成测试中全部通过，所有 PRD 4.1 错误码均在 UI 展示对应人话提示与操作按钮。
- [ ] 保存配置后重启应用，配置依然存在；SQLite 数据库文件中不包含任何明文 API Key；删除配置后系统安全存储中的对应条目被一并清除。
- [ ] 界面上任何位置只展示掩码 Key（如 `sk-****abcd`）。
- [ ] 全部 Rust 与前端自动化测试通过，`clippy -D warnings` 0 警告。

---

## 11. Open Questions（待确认）

1. **内置模型名时效性**：各服务商模型更新较快（如 DeepSeek、通义、Kimi、GPT、Gemini、Grok、Claude 的最新主力型号）。我会在实现时按当前主流稳定型号填入 `providers.toml` 作为默认推荐，同时支持第 3 步「刷新最新列表」与手动输入。你对具体内置哪些型号有特别要求吗？
2. **火山方舟（豆包）的特殊性**：火山方舟早期常用接入点 ID（`ep-xxxx`），现在也支持直接填模型 ID。向导中是否要在火山方舟教程里特别提示“如使用自定义接入点，可在第 3 步手动填入 `ep-` 开头的 ID”？（建议：是）
3. **macOS 钥匙串弹窗体验**：开发调试时每次重新签名二进制，macOS 钥匙串可能会弹出一次权限确认框。是否接受在开发构建（`debug_assertions`）中默认提供可选环境变量切换本地文件/内存存储以便高频调试，而正式 Release 强制使用系统钥匙串？（建议：正式版强制系统钥匙串，测试用内存实现，dev 默认也用系统钥匙串以贴近真实行为，仅在需要时可通过环境变量开关）
