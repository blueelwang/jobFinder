import { useCallback, useEffect, useMemo, useState } from "react";
import {
  aiFetchModels,
  aiSaveConfig,
  aiTestConnection,
  normalizeAppError,
  openExternalUrl,
  type AiConfigRecord,
  type AiProtocol,
  type AppErrorPayload,
  type ModelOption,
  type ProviderInfo,
  type TestResult,
} from "../../lib/api";
import { describeKeyHint, localKeyHint, toFriendlyAiError } from "../../lib/ai-errors";

interface ModelWizardProps {
  providers: ProviderInfo[];
  editingConfig?: AiConfigRecord | null;
  onComplete: (saved: AiConfigRecord) => void;
  onCancel?: () => void;
}

type Step = 1 | 2 | 3;

const PROTOCOL_OPTIONS: { value: AiProtocol; label: string; hint: string }[] = [
  {
    value: "openai_compat",
    label: "OpenAI 兼容协议（推荐，绝大多数中转站通用）",
    hint: "适用于 One-API / New-API / OpenRouter / 多数第三方中转站 / Ollama",
  },
  {
    value: "anthropic",
    label: "Anthropic（Claude 原生协议）",
    hint: "适用于 Claude 官方协议中转站（/v1/messages）",
  },
  {
    value: "gemini",
    label: "Google Gemini 原生协议",
    hint: "适用于 Gemini 原生接口中转站",
  },
];

export function ModelWizard({
  providers,
  editingConfig = null,
  onComplete,
  onCancel,
}: ModelWizardProps) {
  const isEditing = Boolean(editingConfig);
  const defaultProvider =
    (editingConfig ? providers.find((p) => p.id === editingConfig.provider_id) : providers[0]) ??
    providers[0];

  const [step, setStep] = useState<Step>(isEditing ? 2 : 1);
  const [showMoreDomestic, setShowMoreDomestic] = useState(false);
  const [selectedProviderId, setSelectedProviderId] = useState<string>(defaultProvider?.id ?? "");
  const [apiKey, setApiKey] = useState<string>("");
  const [showKey, setShowKey] = useState<boolean>(false);
  const [clipboardTip, setClipboardTip] = useState<string | null>(null);

  const [customBaseUrl, setCustomBaseUrl] = useState<string>(editingConfig?.custom_base_url ?? "");
  const [customProtocol, setCustomProtocol] = useState<AiProtocol>(
    editingConfig?.custom_protocol ?? defaultProvider?.protocol ?? "openai_compat",
  );

  const selectedProvider = useMemo(
    () => providers.find((p) => p.id === selectedProviderId) ?? defaultProvider,
    [providers, selectedProviderId, defaultProvider],
  );

  const [modelId, setModelId] = useState<string>(editingConfig?.model_id ?? "");
  const [customModelId, setCustomModelId] = useState<string>("");
  const [modelSearch, setModelSearch] = useState<string>("");
  const [displayName, setDisplayName] = useState<string>(editingConfig?.display_name ?? "");
  const [liveModels, setLiveModels] = useState<ModelOption[] | null>(null);
  const [fetchingModels, setFetchingModels] = useState<boolean>(false);
  const [fetchError, setFetchError] = useState<string | null>(null);

  const [testing, setTesting] = useState<boolean>(false);
  const [testSuccess, setTestSuccess] = useState<{
    result: TestResult;
    saved: AiConfigRecord;
  } | null>(null);
  const [testError, setTestError] = useState<AppErrorPayload | null>(null);
  const [saving, setSaving] = useState<boolean>(false);

  const effectiveBaseUrl = customBaseUrl.trim() || undefined;
  const effectiveProtocol =
    selectedProvider &&
    (selectedProvider.requires_base_url || customProtocol !== selectedProvider.protocol)
      ? customProtocol
      : undefined;

  const loadLiveModels = useCallback(async () => {
    if (!selectedProvider) {
      return;
    }
    setFetchingModels(true);
    setFetchError(null);
    try {
      const models = await aiFetchModels({
        provider_id: selectedProvider.id,
        api_key: apiKey.trim() || undefined,
        config_id: editingConfig?.id,
        custom_base_url: effectiveBaseUrl,
        custom_protocol: effectiveProtocol,
      });
      setLiveModels(models);
      if (models.length > 0) {
        setModelId((prev) => {
          if (prev && models.some((m) => m.id === prev)) {
            return prev;
          }
          return models[0].id;
        });
      }
    } catch (err) {
      const appErr = normalizeAppError(err);
      const friendly = toFriendlyAiError(appErr, selectedProvider);
      setLiveModels(null);
      setFetchError(
        `未能自动拉取官网实时模型列表（${friendly.title}），请手动输入模型 ID 或点重新拉取`,
      );
      // 拉取失败时才回退到内置参考型号（若有）
      if (selectedProvider.models.length > 0) {
        setModelId((prev) => prev || selectedProvider.models[0].id);
      }
    } finally {
      setFetchingModels(false);
    }
  }, [selectedProvider, apiKey, editingConfig?.id, effectiveBaseUrl, effectiveProtocol]);

  // 进入第 3 步时默认自动拉取官网 / 中转站最新模型列表
  useEffect(() => {
    if (step === 3) {
      void loadLiveModels();
    }
  }, [step, loadLiveModels]);

  if (!selectedProvider) {
    return <div className="card">暂未加载到服务商配置。</div>;
  }

  const domesticP0 = providers.filter((p) => p.group === "domestic" && p.priority === "p0");
  const domesticP1 = providers.filter((p) => p.group === "domestic" && p.priority === "p1");
  const customProviders = providers.filter((p) => p.group === "custom");
  const foreignProviders = providers.filter((p) => p.group === "foreign");

  const isLiveList = liveModels !== null && liveModels.length > 0;
  const baseModels = isLiveList ? liveModels : selectedProvider.models;
  const searchLower = modelSearch.trim().toLowerCase();
  const visibleModels = searchLower
    ? baseModels.filter(
        (m) =>
          m.id.toLowerCase().includes(searchLower) || m.name.toLowerCase().includes(searchLower),
      )
    : baseModels;

  const activeModelId = customModelId.trim() || modelId;

  const keyHintCode = localKeyHint(apiKey, selectedProvider.key_prefix);
  const keyHint = describeKeyHint(keyHintCode, selectedProvider);

  const baseUrlInvalid =
    customBaseUrl.trim().length > 0 &&
    !customBaseUrl.trim().startsWith("https://") &&
    !customBaseUrl.trim().startsWith("http://");

  const handleSelectProvider = (provider: ProviderInfo) => {
    setSelectedProviderId(provider.id);
    setCustomBaseUrl("");
    setCustomProtocol(provider.protocol);
    setModelId("");
    setCustomModelId("");
    setModelSearch("");
    setLiveModels(null);
    setFetchError(null);
    setTestError(null);
    setTestSuccess(null);
  };

  const handlePasteClipboard = async () => {
    setClipboardTip(null);
    try {
      if (!navigator.clipboard?.readText) {
        setClipboardTip("当前环境不支持自动读取剪贴板，请直接按 Command+V 粘贴。");
        return;
      }
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        setClipboardTip("剪贴板是空的，请先去官网复制 API Key。");
        return;
      }
      setApiKey(text.trim());
      setClipboardTip("已从剪贴板粘贴（并自动去除了首尾空格）。");
    } catch {
      setClipboardTip("无法读取剪贴板，请直接按 Command+V 手动粘贴。");
    }
  };

  const handleOpenUrl = async (url: string) => {
    try {
      await openExternalUrl(url);
    } catch {
      // 浏览器环境下静默处理
    }
  };

  const handleTestAndSave = async () => {
    if (!activeModelId) {
      setTestError({ code: "core.invalid_input", message: "请先选择或输入一个模型 ID" });
      return;
    }
    setTesting(true);
    setTestError(null);
    setTestSuccess(null);
    try {
      const result = await aiTestConnection({
        provider_id: selectedProvider.id,
        model_id: activeModelId,
        api_key: apiKey.trim() || undefined,
        config_id: editingConfig?.id,
        custom_base_url: effectiveBaseUrl,
        custom_protocol: effectiveProtocol,
      });

      const saved = await aiSaveConfig({
        id: editingConfig?.id,
        provider_id: selectedProvider.id,
        display_name: displayName.trim() || undefined,
        model_id: activeModelId,
        api_key: apiKey.trim() || undefined,
        custom_base_url: effectiveBaseUrl,
        custom_protocol: effectiveProtocol,
        tested_ok: true,
      });

      setTestSuccess({ result, saved });
    } catch (err) {
      setTestError(normalizeAppError(err));
    } finally {
      setTesting(false);
    }
  };

  const handleSaveWithoutTest = async () => {
    if (!activeModelId) {
      setTestError({ code: "core.invalid_input", message: "请先选择或输入一个模型 ID" });
      return;
    }
    setSaving(true);
    setTestError(null);
    try {
      const saved = await aiSaveConfig({
        id: editingConfig?.id,
        provider_id: selectedProvider.id,
        display_name: displayName.trim() || undefined,
        model_id: activeModelId,
        api_key: apiKey.trim() || undefined,
        custom_base_url: effectiveBaseUrl,
        custom_protocol: effectiveProtocol,
        tested_ok: false,
      });
      onComplete(saved);
    } catch (err) {
      setTestError(normalizeAppError(err));
    } finally {
      setSaving(false);
    }
  };

  const baseUrlSatisfied =
    !baseUrlInvalid && (!selectedProvider.requires_base_url || customBaseUrl.trim().length > 0);
  const canProceedFromStep2 = (isEditing || apiKey.trim().length > 0) && baseUrlSatisfied;
  const friendlyError = testError ? toFriendlyAiError(testError, selectedProvider) : null;

  return (
    <section className="wizard" aria-label={isEditing ? "编辑模型配置" : "模型配置向导"}>
      <header className="wizard-header">
        <div>
          <h2>{isEditing ? `编辑配置 · ${selectedProvider.name}` : "配置你的 AI 模型"}</h2>
          <p className="muted">无需理解复杂参数，跟着 3 步完成配置，第 3 步自动拉取最新可用模型</p>
        </div>
        {onCancel && (
          <button type="button" className="btn btn-ghost" onClick={onCancel}>
            返回
          </button>
        )}
      </header>

      <ol className="stepper" aria-label="配置步骤">
        <li className={step === 1 ? "active" : step > 1 ? "done" : ""}>
          <span className="step-num">1</span> 选服务商 / 中转站
        </li>
        <li className={step === 2 ? "active" : step > 2 ? "done" : ""}>
          <span className="step-num">2</span> 填 API Key
          {selectedProvider.requires_base_url ? " 与中转地址" : ""}
        </li>
        <li className={step === 3 ? "active" : ""}>
          <span className="step-num">3</span> 选最新模型并测试
        </li>
      </ol>

      {step === 1 && (
        <div className="wizard-body">
          <div className="provider-group">
            <h3>国内官方服务商（推荐，直接可用）</h3>
            <div className="provider-grid">
              {[...domesticP0, ...(showMoreDomestic ? domesticP1 : [])].map((provider) => {
                const selected = provider.id === selectedProvider.id;
                return (
                  <button
                    key={provider.id}
                    type="button"
                    aria-pressed={selected}
                    className={`provider-card ${selected ? "selected" : ""}`}
                    onClick={() => handleSelectProvider(provider)}
                  >
                    <div className="provider-card-top">
                      <strong>{provider.name}</strong>
                      <div className="badges">
                        {provider.badges.map((b) => (
                          <span
                            key={b}
                            className={`badge ${b === "新手推荐" ? "badge-accent" : ""}`}
                          >
                            {b}
                          </span>
                        ))}
                      </div>
                    </div>
                    <p className="muted">{provider.description}</p>
                  </button>
                );
              })}
            </div>
            {domesticP1.length > 0 && (
              <button
                type="button"
                className="btn btn-link"
                onClick={() => setShowMoreDomestic((v) => !v)}
              >
                {showMoreDomestic
                  ? "收起更多国内服务商"
                  : `展开更多国内服务商（+${domesticP1.length} 家）`}
              </button>
            )}
          </div>

          {customProviders.length > 0 && (
            <div className="provider-group">
              <h3>第三方 API 中转站 / 自定义接口</h3>
              <div className="provider-grid">
                {customProviders.map((provider) => {
                  const selected = provider.id === selectedProvider.id;
                  return (
                    <button
                      key={provider.id}
                      type="button"
                      aria-pressed={selected}
                      className={`provider-card ${selected ? "selected" : ""}`}
                      onClick={() => handleSelectProvider(provider)}
                    >
                      <div className="provider-card-top">
                        <strong>{provider.name}</strong>
                        <div className="badges">
                          {provider.badges.map((b) => (
                            <span key={b} className="badge badge-accent">
                              {b}
                            </span>
                          ))}
                        </div>
                      </div>
                      <p className="muted">{provider.description}</p>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          <div className="provider-group">
            <h3>国外官方服务商（需要海外网络）</h3>
            <div className="provider-grid">
              {foreignProviders.map((provider) => {
                const selected = provider.id === selectedProvider.id;
                return (
                  <button
                    key={provider.id}
                    type="button"
                    aria-pressed={selected}
                    className={`provider-card ${selected ? "selected" : ""}`}
                    onClick={() => handleSelectProvider(provider)}
                  >
                    <div className="provider-card-top">
                      <strong>{provider.name}</strong>
                      <div className="badges">
                        {provider.badges.map((b) => (
                          <span key={b} className="badge badge-warn">
                            {b}
                          </span>
                        ))}
                      </div>
                    </div>
                    <p className="muted">{provider.description}</p>
                  </button>
                );
              })}
            </div>
          </div>

          <footer className="wizard-footer">
            <span className="muted">已选择：{selectedProvider.name}</span>
            <button type="button" className="btn btn-primary" onClick={() => setStep(2)}>
              下一步：填写凭证
            </button>
          </footer>
        </div>
      )}

      {step === 2 && (
        <div className="wizard-body">
          <div className="key-step-grid">
            <div className="card tutorial-card">
              <h3>如何配置 {selectedProvider.name}</h3>
              <ol className="tutorial-list">
                {selectedProvider.tutorial_steps.map((s, idx) => (
                  <li key={idx}>{s}</li>
                ))}
              </ol>
              {!selectedProvider.requires_base_url && (
                <button
                  type="button"
                  className="btn btn-secondary"
                  onClick={() => handleOpenUrl(selectedProvider.console_url)}
                >
                  去官网获取 API Key ↗
                </button>
              )}
            </div>

            <div className="card key-input-card">
              <h3>
                {selectedProvider.requires_base_url
                  ? "填写中转站地址与 API Key"
                  : "粘贴你的 API Key"}
              </h3>
              {isEditing && (
                <p className="muted">
                  当前已保存密钥：<code>{editingConfig?.key_masked}</code>
                  。如不需要更换密钥，可直接留空进入下一步。
                </p>
              )}

              {selectedProvider.requires_base_url && (
                <>
                  <label className="field-label" htmlFor="relay-base-url-input">
                    中转站接口地址（Base URL，必填）
                  </label>
                  <input
                    id="relay-base-url-input"
                    type="url"
                    className="text-input"
                    value={customBaseUrl}
                    onChange={(e) => {
                      setCustomBaseUrl(e.target.value);
                      setLiveModels(null);
                      setTestError(null);
                    }}
                    placeholder="例如 https://api.example.com/v1 或 http://localhost:11434/v1"
                    autoComplete="off"
                  />
                  {baseUrlInvalid && (
                    <div className="hint-warn" role="status">
                      接口地址必须以 https:// 或 http:// 开头
                    </div>
                  )}

                  <label className="field-label" htmlFor="relay-protocol-select">
                    中转站接口协议
                  </label>
                  <select
                    id="relay-protocol-select"
                    className="text-input"
                    value={customProtocol}
                    onChange={(e) => {
                      setCustomProtocol(e.target.value as AiProtocol);
                      setLiveModels(null);
                    }}
                  >
                    {PROTOCOL_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </>
              )}

              <label className="field-label" htmlFor="api-key-input">
                API Key
              </label>
              <div className="input-row">
                <input
                  id="api-key-input"
                  type={showKey ? "text" : "password"}
                  className="text-input"
                  value={apiKey}
                  onChange={(e) => {
                    setApiKey(e.target.value);
                    setLiveModels(null);
                    setTestError(null);
                    setTestSuccess(null);
                  }}
                  placeholder={
                    selectedProvider.key_prefix
                      ? `例如 ${selectedProvider.key_prefix}xxxxxxxx`
                      : "粘贴完整的 API Key"
                  }
                  autoComplete="off"
                />
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => setShowKey((v) => !v)}
                >
                  {showKey ? "隐藏" : "显示"}
                </button>
              </div>

              <div className="input-actions">
                <button type="button" className="btn btn-secondary" onClick={handlePasteClipboard}>
                  从剪贴板粘贴
                </button>
              </div>

              {clipboardTip && <p className="hint-info">{clipboardTip}</p>}

              {keyHint && (
                <div className="hint-warn" role="status">
                  <span>{keyHint.text}</span>
                  {keyHint.canTrim && (
                    <button
                      type="button"
                      className="btn btn-link"
                      onClick={() => setApiKey((k) => k.replace(/\s+/g, ""))}
                    >
                      一键去除空格
                    </button>
                  )}
                </div>
              )}

              {!selectedProvider.requires_base_url && (
                <details className="advanced-box">
                  <summary>使用第三方中转地址（可选）</summary>
                  <div className="advanced-content">
                    <label className="field-label" htmlFor="optional-base-url-input">
                      自定义 Base URL（留空则使用官方默认地址）
                    </label>
                    <input
                      id="optional-base-url-input"
                      type="url"
                      className="text-input"
                      value={customBaseUrl}
                      onChange={(e) => {
                        setCustomBaseUrl(e.target.value);
                        setLiveModels(null);
                      }}
                      placeholder={`官方默认：${selectedProvider.base_url}`}
                    />
                    {baseUrlInvalid && (
                      <div className="hint-warn" role="status">
                        接口地址必须以 https:// 或 http:// 开头
                      </div>
                    )}
                  </div>
                </details>
              )}

              <p className="privacy-note">
                🔒 你的 API Key 仅保存在本机系统钥匙串中，不会上传到任何第三方服务器。
              </p>
            </div>
          </div>

          <footer className="wizard-footer">
            {!isEditing ? (
              <button type="button" className="btn btn-ghost" onClick={() => setStep(1)}>
                上一步
              </button>
            ) : (
              <span />
            )}
            <button
              type="button"
              className="btn btn-primary"
              disabled={!canProceedFromStep2}
              onClick={() => setStep(3)}
            >
              下一步：拉取最新模型列表
            </button>
          </footer>
        </div>
      )}

      {step === 3 && (
        <div className="wizard-body">
          <div className="card">
            <div className="page-header" style={{ marginBottom: "0.75rem" }}>
              <div>
                <h3>
                  {fetchingModels
                    ? "正在拉取官网 / 中转站最新模型列表..."
                    : isLiveList
                      ? `最新可用模型列表（实时拉取，共 ${liveModels.length} 个）`
                      : "选择或手动输入模型 ID"}
                </h3>
                <p className="muted">
                  {isLiveList
                    ? "以下列表直接来自服务商 / 中转站接口实时返回，确保模型名称真实可用"
                    : "如果服务商未开放模型列表接口，请直接输入官网文档中的最新模型 ID"}
                </p>
              </div>
              <button
                type="button"
                className="btn btn-secondary"
                disabled={fetchingModels}
                onClick={() => void loadLiveModels()}
              >
                {fetchingModels ? "拉取中..." : "重新拉取"}
              </button>
            </div>

            {fetchError && (
              <div className="hint-warn" role="status" style={{ marginBottom: "0.75rem" }}>
                <span>{fetchError}</span>
              </div>
            )}

            {baseModels.length > 6 && (
              <div style={{ marginBottom: "0.75rem" }}>
                <input
                  type="search"
                  aria-label="搜索模型"
                  className="text-input"
                  value={modelSearch}
                  onChange={(e) => setModelSearch(e.target.value)}
                  placeholder={`在 ${baseModels.length} 个模型中搜索（例如 deepseek、claude、gpt、qwen...）`}
                />
              </div>
            )}

            {fetchingModels && baseModels.length === 0 ? (
              <p className="muted">正在连接接口获取模型列表，请稍候...</p>
            ) : visibleModels.length > 0 ? (
              <>
                {!isLiveList && (
                  <p className="muted" style={{ marginTop: 0 }}>
                    参考型号（未能实时拉取，请以官网为准或直接在下方手动输入）：
                  </p>
                )}
                <div className="model-grid" style={{ maxHeight: "340px", overflowY: "auto" }}>
                  {visibleModels.map((model) => {
                    const selected = !customModelId.trim() && model.id === modelId;
                    return (
                      <button
                        key={model.id}
                        type="button"
                        aria-pressed={selected}
                        className={`model-card ${selected ? "selected" : ""}`}
                        onClick={() => {
                          setModelId(model.id);
                          setCustomModelId("");
                          setTestError(null);
                          setTestSuccess(null);
                        }}
                      >
                        <div className="provider-card-top">
                          <strong>{model.name}</strong>
                          {model.badges.length > 0 && (
                            <div className="badges">
                              {model.badges.map((b) => (
                                <span
                                  key={b}
                                  className={`badge ${b === "推荐" ? "badge-accent" : ""}`}
                                >
                                  {b}
                                </span>
                              ))}
                            </div>
                          )}
                        </div>
                        <div className="model-meta">
                          <code>{model.id}</code>
                          {model.estimated_cost_hint && (
                            <span className="muted">{model.estimated_cost_hint}</span>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </>
            ) : (
              !fetchingModels && (
                <p className="muted">
                  {modelSearch.trim()
                    ? `没有匹配“${modelSearch}”的模型，请清空搜索词或在下方手动输入模型 ID。`
                    : "未拉取到模型列表，请在下方直接手动输入模型 ID。"}
                </p>
              )
            )}

            <details className="advanced-box" open={!isLiveList && !fetchingModels}>
              <summary>手动输入模型 ID 或配置备注名（可选）</summary>
              <div className="advanced-content">
                <label className="field-label" htmlFor="custom-model-input">
                  手动输入模型 ID（如火山方舟 ep- 接入点或中转站自定义别名）
                </label>
                <input
                  id="custom-model-input"
                  type="text"
                  className="text-input"
                  value={customModelId}
                  onChange={(e) => {
                    setCustomModelId(e.target.value);
                    setTestError(null);
                    setTestSuccess(null);
                  }}
                  placeholder="留空则使用上方选中的模型"
                />

                <label className="field-label" htmlFor="display-name-input">
                  配置备注名（可选）
                </label>
                <input
                  id="display-name-input"
                  type="text"
                  className="text-input"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder={`默认：${selectedProvider.name}`}
                />
              </div>
            </details>
          </div>

          {testSuccess && (
            <div className="result-card success" role="status">
              <div>
                <strong>✅ 配置成功（响应耗时 {testSuccess.result.latency_ms} ms）</strong>
                <p className="muted">
                  已保存 {testSuccess.saved.display_name} · 模型 {testSuccess.saved.model_id}
                </p>
              </div>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => onComplete(testSuccess.saved)}
              >
                开始使用
              </button>
            </div>
          )}

          {friendlyError && (
            <div className="result-card error" role="alert">
              <div>
                <strong>❌ {friendlyError.title}</strong>
                <p>{friendlyError.suggestion}</p>
              </div>
              <div className="result-actions">
                {friendlyError.action === "open_billing" && friendlyError.actionUrl && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => handleOpenUrl(friendlyError.actionUrl!)}
                  >
                    {friendlyError.actionLabel} ↗
                  </button>
                )}
                {friendlyError.action === "open_console" && friendlyError.actionUrl && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => handleOpenUrl(friendlyError.actionUrl!)}
                  >
                    {friendlyError.actionLabel} ↗
                  </button>
                )}
                {friendlyError.action === "switch_provider" && !isEditing && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={() => {
                      setTestError(null);
                      setStep(1);
                    }}
                  >
                    {friendlyError.actionLabel}
                  </button>
                )}
                {friendlyError.action === "retry" && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={testing}
                    onClick={handleTestAndSave}
                  >
                    {friendlyError.actionLabel}
                  </button>
                )}
              </div>
            </div>
          )}

          <footer className="wizard-footer">
            <button type="button" className="btn btn-ghost" onClick={() => setStep(2)}>
              上一步
            </button>
            <div className="footer-right">
              {!testSuccess && (
                <>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    disabled={testing || saving}
                    onClick={handleSaveWithoutTest}
                  >
                    {saving ? "保存中..." : "跳过测试直接保存"}
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={testing || saving || !activeModelId}
                    onClick={handleTestAndSave}
                  >
                    {testing ? "正在测试连接..." : "测试连接并保存"}
                  </button>
                </>
              )}
            </div>
          </footer>
        </div>
      )}
    </section>
  );
}
