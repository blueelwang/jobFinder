# JobFinder · 求职助手

> **愿景：帮助人们更快找到更好的工作。**
>
> 开源（AGPL-3.0）· 免费 · 自带 API Key · 数据只在本机

JobFinder 是一款跨平台的求职助手桌面客户端。它从招聘平台聚合与你最匹配的职位，并借助 AI 结合你的简历做匹配度分析、简历诊断、岗位能力画像和能力测验，让你把时间花在**值得投的职位**上，补齐**真正欠缺的能力**。

> [!NOTE]
> 当前进度：**M0 项目骨架** 与 **M1 `ai-gateway`（模型配置向导、多服务商网关、本地存储与钥匙串）** 已完成，接下来进入 M1 的 `profile`（简历档案）与 `resume-review`（简历分析）。详细需求见 [产品文档 (PRD)](docs/PRD.md)，架构设计见 [技术方案](docs/ARCHITECTURE.md)。

## 核心功能

首期仅支持**技术类岗位**（研发、测试、运维、数据、算法、安全等）。

| 模块 | 说明 |
|---|---|
| ⚙️ **模型配置** | 填入自己的 API Key 即可使用；三步向导 + 图文教程，小白也能配好 |
| 🔍 **职位列表** | 从 BOSS 直聘、中华英才网（可扩展更多平台）拉取职位，按关键词、职位、城市、薪资等条件过滤，并按与简历的匹配程度排序 |
| 📄 **职位详情** | 展示完整职位信息；一键 AI 匹配度分析：能力差距、公司吸引力、职位前景 |
| 📝 **简历分析** | AI 简历打分、目标职位匹配度、分条优化建议 |
| 🏷️ **能力标签** | 按职位关键词 / 职位名汇总多个热门 JD 的能力与技术要求，剔除不合理要求，生成岗位能力画像 |
| 🧪 **能力测验** | 根据简历中的技术与能力生成测验题，结合作答给出针对性的提升方案 |

## 平台支持

| 平台 | 状态 |
|---|---|
| macOS | 🎯 首发（P0） |
| Windows | 规划中 |
| Linux | 规划中 |
| Android | 规划中 |
| iOS | 待评估 |

## 架构原则

可移植性是一等公民：**业务能力全部下沉到与平台无关的核心层，各端只是薄壳。**

```mermaid
flowchart TD
    subgraph Shells["平台壳（薄）"]
        mac["macOS"]
        win["Windows"]
        android["Android"]
    end
    UI["共享 UI 层（Web 技术）"]
    subgraph Core["跨平台核心（无平台依赖）"]
        domain["领域模型 & 用例"]
        sources["职位源适配器<br/>BOSS 直聘 / 可扩展"]
        ai["AI 网关<br/>多模型提供方"]
        storage["本地存储"]
    end
    Shells --> UI --> Core
    domain --> sources
    domain --> ai
    domain --> storage
```

- **核心层**：领域模型、匹配算法、AI 编排与提示词、存储都在这里，可被任意端复用。
- **职位源插件化**：每个招聘平台实现同一个 `JobSource` 接口，新增平台不改动业务代码。
- **AI 服务商可插拔**：以国内模型为主（DeepSeek、通义千问、Kimi、智谱 GLM、豆包等），同时支持 GPT、Gemini、Grok、Claude；新增服务商通常只需加一条配置。
- **纯本地**：无账号、无云同步，简历、职位缓存、分析结果只存本机。

技术栈：**Tauri 2 + Rust 核心 + React / TypeScript UI**，一套代码覆盖桌面与移动端。

## 支持的 AI 服务商

使用 AI 功能需要填入你自己的 API Key，费用由你直接支付给服务商，JobFinder 不经手。

| 国内 | 国外 |
|---|---|
| DeepSeek、阿里云百炼（通义千问）、月之暗面（Kimi）、智谱 AI（GLM）、火山方舟（豆包）、百度千帆（文心）、腾讯混元、MiniMax、硅基流动 | OpenAI（GPT）、Google（Gemini）、xAI（Grok）、Anthropic（Claude） |

> 国外服务商在国内可能需要海外网络环境，应用内支持配置代理。

## 合规与隐私

- 应用只负责找职位和分析，**沟通与投递一律跳转到原平台由你本人完成**，不做自动打招呼 / 自动投递。
- 职位数据通过**用户自己登录**的平台会话、以正常人的浏览频率获取，仅供本人求职使用，不做批量爬取、不转售、不绕过平台的风控或验证码。
- 简历属于敏感个人信息：只存本地，API Key 存入系统钥匙串；调用 AI 前会明确告知将发送给哪个服务方，支持脱敏后再发送。

## 文档

- [产品需求文档 (PRD)](docs/PRD.md)
- [技术方案与架构设计](docs/ARCHITECTURE.md)
- [模块规格：ai-gateway（模型配置与 AI 网关）](docs/SPEC-ai-gateway.md)

## 参与开发

### 环境要求

- **Rust**：stable（edition 2024），通过 [rustup](https://rustup.rs/) 安装
- **Node.js**（≥ 20）与 **pnpm**
- **macOS**：Xcode Command Line Tools（`xcode-select --install`）

### 常用命令

```bash
# 安装前端依赖
pnpm install

# 启动桌面开发版（Tauri 2 + React）
pnpm dev

# 仅启动前端预览
pnpm dev:web

# Rust 单元测试、静态检查与格式检查
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

# 前端类型检查、Lint、测试与构建
pnpm typecheck
pnpm lint:web
pnpm test:web
pnpm build:web
```

> 贡献代码前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)（需签署 CLA）。

## License

本项目采用 **AGPL-3.0 + 商业授权** 双重授权：

- 遵守 [AGPL-3.0](LICENSE)（衍生作品须以相同协议开源，含网络服务场景）即可免费使用。
- 闭源集成、闭源商用等不符合 AGPL-3.0 的用途，须事先取得作者的商业授权。

详见 [LICENSING.md](LICENSING.md)。贡献代码前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)（需签署 CLA）。
