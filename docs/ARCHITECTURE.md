# JobFinder 技术方案 v0.1

| 项目 | 内容 |
|---|---|
| 文档状态 | 草稿，待评审 |
| 对应 PRD | [PRD v0.3](PRD.md) |
| 更新日期 | 2026-12-09 |

---

## 1. 目标与约束

| 约束 | 来源 | 对设计的影响 |
|---|---|---|
| 首发 macOS，后续 Windows / Linux / Android | PRD NF-1 | 业务逻辑全部放在平台无关的 Rust crate 中；平台能力通过端口（trait）注入 |
| 公共能力不局限于一个端 | 用户要求 | 核心 crate 不依赖 Tauri；任何壳（Tauri 桌面 / Tauri 移动 / 命令行 / 未来其他 UI）都能复用 |
| 纯本地、无服务端、无账号 | PRD 1.0、NF-5 | 本地 SQLite + 系统安全存储；不引入任何自有后端 |
| 用户自带 API Key，多服务商 | PRD 4.1 | 协议适配器 + 数据驱动的服务商配置表 |
| 招聘平台无开放 API，不得绕过风控 | PRD 4.2 数据获取约束 | 通过用户本人登录的内嵌 WebView 以正常浏览方式获取数据；遇验证码交给用户 |
| 职位源可扩展（BOSS 直聘 → 中华英才网 → …） | PRD NF-13 | `JobSource` trait + 注册表 |

## 2. 技术选型

| 领域 | 选型 | 说明 |
|---|---|---|
| 语言 | Rust（edition 2024，stable） | 核心层与壳层 |
| 应用壳 | Tauri 2 | 同一工程覆盖 macOS / Windows / Linux / Android / iOS |
| UI | React 19 + TypeScript + Vite | 单套 UI，响应式适配桌面与移动 |
| UI 组件 / 样式 | Tailwind CSS + shadcn/ui | 组件源码可控、易定制 |
| UI 状态 | TanStack Query（后端数据）+ Zustand（界面状态） | |
| 路由 | React Router | |
| 异步运行时 | tokio | 仅在适配器层与应用层使用，核心领域模型不依赖 |
| HTTP | reqwest（rustls，不用 OpenSSL） | 便于交叉编译到 Android / Windows |
| 存储 | SQLite（rusqlite，`bundled`）+ rusqlite_migration | 全平台一致，无需系统库 |
| 安全存储 | 端口 `SecretStore`；桌面用 `keyring` crate（macOS 钥匙串 / Windows 凭据管理器 / Linux Secret Service），Android 后续用 Keystore 实现 | |
| 提示词模板 | minijinja | 模板与代码分离 |
| 结构化输出校验 | serde + schemars（生成 JSON Schema） | |
| 简历解析 | `pdf-extract`（PDF），zip + quick-xml（DOCX） | 先抽纯文本，再交给 AI 结构化 |
| Rust → TS 类型 | ts-rs | 前后端共用类型，避免手写重复定义 |
| 日志 | tracing | 统一脱敏：API Key、手机号、邮箱不入日志 |
| 测试 | cargo test、wiremock（模拟 AI HTTP）、Vitest + Testing Library | |
| 代码质量 | rustfmt、clippy（`-D warnings`）、ESLint、Prettier | |

## 3. 总体架构

### 3.1 分层与依赖方向

依赖只能自上而下，**`jf-core` 不依赖任何其他内部 crate，也不依赖 Tauri**。

```mermaid
flowchart TD
    subgraph Shell["壳层（每个平台一份，越薄越好）"]
        tauri["apps/client/src-tauri<br/>Tauri 命令 / 事件 / 平台端口实现"]
    end
    subgraph UI["UI 层（各端共享）"]
        web["apps/client/src<br/>React + TS"]
    end
    app["jf-app<br/>组装根：创建适配器、装配用例、对外门面 API"]
    ai["jf-ai<br/>AI 网关"]
    sources["jf-sources<br/>招聘平台适配器"]
    storage["jf-storage<br/>SQLite 仓储"]
    resume["jf-resume<br/>简历文本抽取"]
    core["jf-core<br/>领域模型 / 端口 trait / 用例 / 匹配算法"]

    web -- "IPC（invoke / Channel）" --> tauri
    tauri --> app
    app --> ai
    app --> sources
    app --> storage
    app --> resume
    ai --> core
    sources --> core
    storage --> core
    resume --> core
    app --> core
```

### 3.2 端口与适配器（六边形架构）

`jf-core` 只定义**端口（trait）**和**用例**；具体实现由外层提供：

| 端口（trait） | 作用 | 实现位置 | 说明 |
|---|---|---|---|
| `JobSource` | 搜索职位、获取详情、查询登录状态 | `jf-sources`（`boss`、`chinahr`） | 依赖 `BrowserPort` 获取页面数据 |
| `BrowserPort` | 打开登录窗口、在用户会话中加载页面并抽取数据、检测验证码 | 壳层（Tauri WebView） | **平台相关**，每个端实现一次 |
| `AiProvider` | 对话（含流式）、列出模型、测试连接 | `jf-ai`（`openai_compat`、`anthropic`、`gemini`） | |
| `SecretStore` | 存取 API Key 等机密 | 壳层（桌面：`keyring`） | **平台相关** |
| `*Repository` | 简历、职位、分析结果、测验、配置的持久化 | `jf-storage` | |
| `ResumeExtractor` | PDF / DOCX → 纯文本 | `jf-resume` | |
| `Clock`、`Notifier` | 时间、系统通知 | `jf-app` / 壳层 | 便于测试 |

新增平台（如 Android）只需在壳层实现 `BrowserPort`、`SecretStore`、`Notifier`；新增招聘平台只需在 `jf-sources` 实现 `JobSource` 并注册。

## 4. 仓库结构

```
jobFinder/
├── Cargo.toml                  # Rust workspace
├── package.json                # pnpm workspace 根（脚本入口）
├── pnpm-workspace.yaml
├── crates/
│   ├── jf-core/                # 领域模型、端口 trait、用例、匹配算法（无 IO）
│   ├── jf-ai/                  # AI 网关：协议适配器、服务商配置表、提示词、错误映射
│   │   ├── providers.toml      # 服务商配置表（数据驱动，见 6.2）
│   │   └── prompts/            # 提示词模板（版本化）
│   ├── jf-sources/             # 招聘平台适配器：boss、chinahr；节流器
│   ├── jf-storage/             # SQLite 仓储与迁移脚本
│   ├── jf-resume/              # 简历文本抽取
│   └── jf-app/                 # 组装根 + 门面 API（壳层唯一依赖的入口）
├── apps/
│   └── client/                 # Tauri 2 工程（桌面 + 移动共用）
│       ├── src/                # React UI
│       └── src-tauri/          # 壳层：Tauri 命令、平台端口实现
├── docs/
│   ├── PRD.md
│   ├── ARCHITECTURE.md         # 本文档
│   └── SPEC-<模块id>.md        # 各模块详细规格（后续）
└── LICENSE / LICENSING.md / CONTRIBUTING.md
```

## 5. 领域模型（`jf-core`）

```mermaid
erDiagram
    PROFILE ||--o{ RESUME_VERSION : has
    PROFILE ||--|| PREFERENCES : has
    JOB }o--|| SOURCE : "comes from"
    JOB ||--o{ JOB_MARK : "marked by user"
    ANALYSIS }o--|| JOB : "about (optional)"
    ANALYSIS }o--|| RESUME_VERSION : "based on"
    SKILL_MAP ||--o{ SKILL_TAG : contains
    QUIZ ||--o{ QUIZ_QUESTION : contains
    QUIZ ||--o{ QUIZ_ATTEMPT : "answered in"
    AI_CONFIG ||--o{ USAGE_RECORD : produces
```

| 实体 | 关键字段 |
|---|---|
| `Profile` | id、名称（求职方向）、当前简历版本 |
| `ResumeVersion` | id、原始文本、结构化档案（`ResumeData`：基本信息 / 经历 / 项目 / 技能 / 教育）、创建时间 |
| `Preferences` | 关键词、职位类别（仅技术类）、城市列表、薪资区间、经验、学历、公司规模、行业 |
| `Job` | `source` + `source_job_id`（唯一）、职位名、公司、薪资（`SalaryRange`：最低 / 最高 / 月数，单位元）、城市 / 区域、经验、学历、技能标签、JD 正文、原平台链接、`dedup_key`、抓取时间 |
| `JobMark` | 收藏 / 不感兴趣（原因）/ 已投递 |
| `MatchScore` | 总分 0–100 + 各维度得分（可解释，PRD JL-10） |
| `Analysis` | 类型（职位匹配 / 简历评审 / …）、关联对象、`input_hash`（缓存键）、所用模型、结构化结果 JSON、提示词版本、时间 |
| `SkillMap` | 查询条件、样本 JD 数、能力标签（频次 / 硬性占比 / 类别）、被剔除的要求及原因 |
| `Quiz` / `QuizAttempt` | 题目、作答、得分、报告、提升方案 |
| `AiConfig` | 服务商 id、模型、是否默认、按功能分配、Key 引用（Key 本身在 `SecretStore`） |

**匹配分（规则粗排）** 为纯函数，放在 `jf-core::matching`，便于单测与调参：

```rust
pub fn score(job: &Job, resume: &ResumeData, prefs: &Preferences, w: &Weights) -> MatchScore
```

维度：关键词 / 技能命中率、职位名相似度、城市、薪资区间重合度、经验符合度、学历符合度。权重默认值写在 `Weights::default()`，后续可在设置中调整。

## 6. AI 网关（`jf-ai`）

### 6.1 协议适配器

| 适配器 | 覆盖服务商 |
|---|---|
| `openai_compat` | OpenAI、DeepSeek、阿里云百炼、月之暗面、智谱、火山方舟、百度千帆、腾讯混元、MiniMax、硅基流动、xAI、自定义 |
| `anthropic` | Anthropic（Claude） |
| `gemini` | Google（Gemini） |

```rust
#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn chat(&self, req: ChatRequest) -> Result<ChatResponse, AiError>;
    fn chat_stream(&self, req: ChatRequest) -> BoxStream<'static, Result<ChatChunk, AiError>>;
    async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError>;
}
```

### 6.2 服务商配置表（数据驱动）

服务商信息写在 `crates/jf-ai/providers.toml`，编译时嵌入，新增兼容服务商无需改代码：

```toml
[[provider]]
id = "deepseek"
name = "DeepSeek（深度求索）"
group = "domestic"            # domestic | foreign
protocol = "openai_compat"    # openai_compat | anthropic | gemini
base_url = "https://api.deepseek.com"
order = 1                     # 向导中排第一（PRD MC-2）
badges = ["新手推荐", "国内直连", "中文能力强"]
key_pattern = "^sk-[A-Za-z0-9]{20,}$"
console_url = "https://platform.deepseek.com/api_keys"
tutorial = "tutorials/deepseek.md"
needs_overseas_network = false
# 推荐模型与参考价格随版本更新，以官方为准
```

### 6.3 错误映射

适配器把各家错误统一为 `AiErrorKind`，**只把错误码传给 UI**，UI 负责转换成人话与操作按钮（PRD 4.1 错误提示对照表）：

`Auth` · `InsufficientBalance` · `ModelNotFound` · `RateLimited` · `Network` · `Timeout` · `ServerError` · `InvalidResponse` · `ContentFiltered`

### 6.4 提示词与结构化输出

- 每个 AI 功能一个模板：`prompts/<功能>/v<N>.md.j2`，头部记录版本号；分析结果中保存所用版本，便于对比与回归。
- 输出要求 JSON，按 `schemars` 生成的 Schema 校验；校验失败时附带错误信息重试一次，仍失败则返回 `InvalidResponse`。
- 缓存键 `input_hash = hash(功能, 提示词版本, 模型, 规范化输入)`，命中则不再调用（NF-11）。
- 发送前统一经过脱敏器（PRD PF-5）。

## 7. 职位源（`jf-sources`）

### 7.1 接口

```rust
#[async_trait]
pub trait JobSource: Send + Sync {
    fn id(&self) -> SourceId;                       // "boss" | "chinahr"
    fn info(&self) -> SourceInfo;                   // 名称、登录页、支持的筛选项
    async fn session(&self) -> Result<SessionStatus, SourceError>;
    async fn search(&self, q: &JobQuery, page: u32) -> Result<JobPage, SourceError>;
    async fn detail(&self, id: &SourceJobId) -> Result<JobDetail, SourceError>;
    fn job_url(&self, id: &SourceJobId) -> String;  // 跳转原平台（PRD JI-2）
}
```

### 7.2 数据获取方式

```mermaid
sequenceDiagram
    participant UI
    participant App as jf-app
    participant Src as JobSource（boss）
    participant Br as BrowserPort（壳层 WebView）
    participant Site as 招聘平台

    UI->>App: 搜索职位
    App->>Src: search(query, page)
    Src->>Src: 节流器放行（随机间隔、每日上限）
    Src->>Br: load(搜索页 URL, 抽取脚本)
    Br->>Site: 以用户登录态正常加载页面
    Site-->>Br: 页面
    alt 出现验证码 / 风控页
        Br-->>Src: Challenge
        Src-->>App: SourceError::NeedsUserAction
        App-->>UI: 弹出可见窗口，请用户本人处理
    else 正常
        Br-->>Src: 抽取结果（JSON）
        Src-->>App: JobPage（领域模型）
    end
```

要点：

- **只读取页面本身呈现给用户的数据**：在用户登录的 WebView 中打开平台的正常页面，抽取页面上已经渲染出的内容；不伪造签名 / Token，不直接调用平台私有接口，不做任何验证码或风控绕过。
- **节流器**：每个平台独立配置——页面间随机间隔（默认 3–8 秒）、单次搜索最多页数、每日请求上限；超出后提示用户稍后再试。
- **解析与适配分离**：页面抽取脚本 + Rust 解析函数，解析函数使用录制的页面样本（脱敏）做单测，平台改版时能快速定位。
- **职位类别过滤**：搜索时只使用技术类类别；结果再经 `jf-core` 的技术类判定兜底（PRD 第 2 节）。
- **跨平台去重**：`dedup_key = hash(规范化公司名, 规范化职位名, 城市)`。

## 8. 存储（`jf-storage`）

- 单个 SQLite 文件，位于系统应用数据目录（由壳层传入路径）。
- 迁移脚本按序号存放在 `crates/jf-storage/migrations/`，启动时自动执行。
- 表：`profiles`、`resume_versions`、`preferences`、`jobs`、`job_marks`、`analyses`、`skill_maps`、`quizzes`、`quiz_attempts`、`ai_configs`、`usage_records`、`settings`。
- 结构化结果（`ResumeData`、分析结果等）以 JSON 列存储，并带 `schema_version` 以便升级。
- **API Key 不进数据库**，只存 `SecretStore` 中的引用名。
- 支持导出 / 导入（PRD NF-7a，导出不含 Key）与一键清除（NF-8）。

## 9. 前后端通信

- 壳层每个 Tauri 命令只做一件事：把参数转交给 `jf-app` 门面，并把结果 / 错误序列化返回。**命令中不写业务逻辑。**
- 统一错误结构：`{ code: string, message: string, detail?: object }`，`code` 为稳定的机器可读码（如 `ai.insufficient_balance`、`source.needs_user_action`）。
- AI 流式输出使用 Tauri `Channel` 推送分片。
- 请求 / 响应类型在 Rust 中定义，通过 ts-rs 生成到 `apps/client/src/bindings/`，禁止手写重复类型。

初版门面 API（按模块）：

| 模块 | 命令 |
|---|---|
| `ai-gateway` | `ai_list_providers`、`ai_save_config`、`ai_test_connection`、`ai_list_models`、`ai_set_default` |
| `profile` | `profile_import_resume`、`profile_get`、`profile_update`、`prefs_get`、`prefs_set` |
| `job-source` | `source_list`、`source_login`、`source_session` |
| `job-list` | `jobs_search`、`jobs_cached`、`job_mark` |
| `job-insight` | `job_detail`、`job_analyze`（流式）、`job_open_original` |
| `resume-review` | `resume_review`（流式） |

## 10. 可移植性策略

| 措施 | 说明 |
|---|---|
| 核心无平台依赖 | `jf-core` 只依赖 serde / thiserror / async-trait 等纯库 |
| 平台能力全部是端口 | `BrowserPort`、`SecretStore`、`Notifier`，由各端壳层实现 |
| 避免 C 系统库 | reqwest 用 rustls；SQLite 用 bundled |
| 交叉编译检查 | CI 中对除壳层外的 crate 执行 `cargo check --target`（Windows、Android aarch64），尽早发现不可移植代码 |
| UI 响应式 | 桌面侧边栏布局 / 移动底部导航，同一套组件 |

## 11. 安全与隐私

- API Key、平台会话只存在系统安全存储 / WebView 自身的 Cookie 存储中。
- `tracing` 统一脱敏层；日志默认不记录 AI 请求正文。
- 首次向某服务商发送简历前弹窗告知（PRD NF-7）。
- Tauri 能力（capabilities）最小化：只开放用到的命令与插件权限；内嵌招聘平台 WebView 不暴露任何 IPC。
- CSP 限制 UI 只能加载本地资源。

## 12. 测试策略

| 层级 | 对象 | 工具 / 方式 |
|---|---|---|
| 单元 | 匹配算法、去重、脱敏、错误映射、提示词渲染、页面解析 | `cargo test`，解析用脱敏样本 |
| 集成 | AI 适配器 | wiremock 模拟各服务商 HTTP（成功 / 401 / 402 / 429 / 流式） |
| 集成 | 存储 | 临时 SQLite 文件，覆盖迁移与仓储 |
| 组件 | UI 关键组件（模型配置向导等） | Vitest + Testing Library |
| 端到端 | 主流程冒烟 | 后续引入（Tauri WebDriver） |
| 提示词评测 | AI 输出质量 | 固定样本集 + 人工评分表，提示词升级时回归 |

真实招聘平台与真实 AI 服务不进入自动化测试。

## 13. 常用命令（骨架完成后生效）

```bash
pnpm install                     # 安装前端依赖
pnpm dev                         # 启动桌面开发版（tauri dev）
pnpm build                       # 打包桌面应用（tauri build）
cargo test --workspace           # Rust 测试
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
pnpm -C apps/client test         # 前端测试
pnpm -C apps/client lint
```

## 14. 开发边界

- **始终**：提交前通过 fmt / clippy / 测试；新业务逻辑放进 `jf-core` 或对应 crate，而不是 Tauri 命令或 React 组件；新增类型走 ts-rs 生成。
- **先确认**：新增 crate 或重量级依赖、修改数据库表结构、调整 Tauri 权限、改变数据获取方式。
- **禁止**：提交密钥或真实简历；在日志中输出 Key / 个人信息；绕过平台验证码或风控；在应用内代替用户投递 / 打招呼。

## 15. 关键决策记录

| # | 决策 | 理由 | 放弃的方案 |
|---|---|---|---|
| D1 | Tauri 2 + Rust 核心 | 一套工程覆盖桌面与移动；包体小；核心可脱离 Tauri 复用 | Electron、Flutter、KMP（见 PRD 6.2） |
| D2 | 六边形架构，平台能力作为端口 | 新增平台只需实现少量端口 | 在 Tauri 命令中直接写逻辑 |
| D3 | 通过用户登录的 WebView 读取页面数据 | 合规、稳定，不触碰平台风控 | 直接调用私有接口 / 逆向签名 |
| D4 | AI 服务商数据驱动 + 3 种协议适配器 | 国内服务商多为 OpenAI 兼容，新增成本最低 | 每家一个适配器 |
| D5 | rusqlite（bundled） | 全平台一致，移动端无额外依赖 | sqlx（异步但移动端配置更复杂） |
| D6 | ts-rs 生成 TS 类型 | 前后端单一类型来源 | 手写 TS 类型 |

## 16. M0 任务（项目骨架）

- [x] 建立 Cargo workspace 与 6 个 crate，依赖方向符合 3.1，`cargo test` 通过
  - 验证：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`
- [x] `jf-core`：定义领域模型与端口 trait 初版；实现匹配算法规则粗排并附单测
- [x] `jf-ai`：`providers.toml` 收录 PRD 4.1.1 的 P0 / P1 服务商，加载与校验通过单测（DeepSeek `order = 1`）
- [x] 建立 `apps/client` Tauri 2 + React 工程，通过示例命令 `app_info` / `ai_list_providers` 调用 `jf-app`
- [x] 前端：ESLint / Prettier / Vitest 配置，示例测试通过
- [x] README 补充开发环境与命令
