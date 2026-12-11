interface WelcomeGuideProps {
  onStartWizard: () => void;
  onSkip: () => void;
}

export function WelcomeGuide({ onStartWizard, onSkip }: WelcomeGuideProps) {
  return (
    <section className="welcome-card" aria-label="欢迎引导">
      <div className="welcome-badge">首次使用引导</div>
      <h1>欢迎来到 JobFinder · 求职助手</h1>
      <p className="vision">帮助人们更快找到更好的工作</p>
      <p className="muted">
        JobFinder 是一款开源免费、纯本地运行的求职助手。只需填入你自己的 AI 服务商 API Key
        ，即可使用简历诊断、岗位匹配分析、能力画像和能力测验。
      </p>

      <div className="welcome-highlights">
        <div className="highlight-item">
          <strong>3 步上手</strong>
          <span>选服务商 → 粘贴 Key → 测试连接，内置保姆级步骤指引</span>
        </div>
        <div className="highlight-item">
          <strong>国内直连优先</strong>
          <span>默认推荐 DeepSeek，也支持通义千问、Kimi、智谱、豆包与 GPT / Claude / Gemini</span>
        </div>
        <div className="highlight-item">
          <strong>安全与隐私</strong>
          <span>API Key 仅存入本机系统钥匙串，简历与数据不上传任何第三方服务器</span>
        </div>
      </div>

      <div className="welcome-actions">
        <button type="button" className="btn btn-primary btn-lg" onClick={onStartWizard}>
          3 分钟配置 AI 模型
        </button>
        <button type="button" className="btn btn-ghost" onClick={onSkip}>
          先逛逛，稍后配置
        </button>
      </div>
    </section>
  );
}
