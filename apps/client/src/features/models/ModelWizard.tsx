import { useMemo, useState } from "react";
import {
  aiFetchModels,
  aiSaveConfig,
  aiTestConnection,
  normalizeAppError,
  openExternalUrl,
  type AiConfigRecord,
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

  const selectedProvider = useMemo(
    () => providers.find((p) => p.id === selectedProviderId) ?? defaultProvider,
    [providers, selectedProviderId, defaultProvider],
  );

  const defaultModelId = useMemo(() => {
    if (editingConfig && editingConfig.provider_id === selectedProvider?.id) {
      return editingConfig.model_id;
    }
    return (
      selectedProvider?.models.find((m) => m.recommended)?.id ??
      selectedProvider?.models[0]?.id ??
      ""
    );
  }, [editingConfig, selectedProvider]);

  const [modelId, setModelId] = useState<string>(defaultModelId);
  const [customModelId, setCustomModelId] = useState<string>("");
  const [displayName, setDisplayName] = useState<string>(editingConfig?.display_name ?? "");
  const [fetchedModels, setFetchedModels] = useState<ModelOption[] | null>(null);
  const [fetchingModels, setFetchingModels] = useState<boolean>(false);
  const [fetchError, setFetchError] = useState<string | null>(null);

  const [testing, setTesting] = useState<boolean>(false);
  const [testSuccess, setTestSuccess] = useState<{
    result: TestResult;
    saved: AiConfigRecord;
  } | null>(null);
  const [testError, setTestError] = useState<AppErrorPayload | null>(null);
  const [saving, setSaving] = useState<boolean>(false);

  if (!selectedProvider) {
    return <div className="card">暂未加载到服务商配置。</div>;
  }

  const domesticP0 = providers.filter((p) => p.group === "domestic" && p.priority === "p0");
  const domesticP1 = providers.filter((p) => p.group === "domestic" && p.priority === "p1");
  const foreignProviders = providers.filter((p) => p.group === "foreign");

  const visibleModels = fetchedModels ?? selectedProvider.models;
  const activeModelId = customModelId.trim() || modelId;

  const keyHintCode = localKeyHint(apiKey, selectedProvider.key_prefix);
  const keyHint = describeKeyHint(keyHintCode, selectedProvider);

  const handleSelectProvider = (provider: ProviderInfo) => {
    setSelectedProviderId(provider.id);
    const rec = provider.models.find((m) => m.recommended)?.id ?? provider.models[0]?.id ?? "";
    setModelId(rec);
    setCustomModelId("");
    setFetchedModels(null);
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

  const handleRefreshModels = async () => {
    setFetchingModels(true);
    setFetchError(null);
    try {
      const models = await aiFetchModels({
        provider_id: selectedProvider.id,
        api_key: apiKey.trim() || undefined,
        config_id: editingConfig?.id,
      });
      setFetchedModels(models);
    } catch (err) {
      const appErr = normalizeAppError(err);
      const friendly = toFriendlyAiError(appErr, selectedProvider);
      setFetchError(`刷新失败：${friendly.title}（已保留内置推荐列表）`);
    } finally {
      setFetchingModels(false);
    }
  };

  const handleTestAndSave = async () => {
    if (!activeModelId) {
      setTestError({ code: "core.invalid_input", message: "请先选择一个模型" });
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
      });

      const saved = await aiSaveConfig({
        id: editingConfig?.id,
        provider_id: selectedProvider.id,
        display_name: displayName.trim() || undefined,
        model_id: activeModelId,
        api_key: apiKey.trim() || undefined,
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
      setTestError({ code: "core.invalid_input", message: "请先选择一个模型" });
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
        tested_ok: false,
      });
      onComplete(saved);
    } catch (err) {
      setTestError(normalizeAppError(err));
    } finally {
      setSaving(false);
    }
  };

  const canProceedFromStep2 = isEditing || apiKey.trim().length > 0;
  const friendlyError = testError ? toFriendlyAiError(testError, selectedProvider) : null;

  return (
    <section className="wizard" aria-label={isEditing ? "编辑模型配置" : "模型配置向导"}>
      <header className="wizard-header">
        <div>
          <h2>{isEditing ? `编辑配置 · ${selectedProvider.name}` : "配置你的 AI 模型"}</h2>
          <p className="muted">无需理解专业参数，跟着 3 步完成配置</p>
        </div>
        {onCancel && (
          <button type="button" className="btn btn-ghost" onClick={onCancel}>
            返回
          </button>
        )}
      </header>

      <ol className="stepper" aria-label="配置步骤">
        <li className={step === 1 ? "active" : step > 1 ? "done" : ""}>
          <span className="step-num">1</span> 选服务商
        </li>
        <li className={step === 2 ? "active" : step > 2 ? "done" : ""}>
          <span className="step-num">2</span> 填 API Key
        </li>
        <li className={step === 3 ? "active" : ""}>
          <span className="step-num">3</span> 选模型并测试
        </li>
      </ol>

      {step === 1 && (
        <div className="wizard-body">
          <div className="provider-group">
            <h3>国内服务商（推荐，直接可用）</h3>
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

          <div className="provider-group">
            <h3>国外服务商（需要海外网络）</h3>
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
              下一步：获取 API Key
            </button>
          </footer>
        </div>
      )}

      {step === 2 && (
        <div className="wizard-body">
          <div className="key-step-grid">
            <div className="card tutorial-card">
              <h3>如何获取 {selectedProvider.name} 的 API Key</h3>
              <ol className="tutorial-list">
                {selectedProvider.tutorial_steps.map((s, idx) => (
                  <li key={idx}>{s}</li>
                ))}
              </ol>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => handleOpenUrl(selectedProvider.console_url)}
              >
                去官网获取 API Key ↗
              </button>
            </div>

            <div className="card key-input-card">
              <h3>粘贴你的 API Key</h3>
              {isEditing && (
                <p className="muted">
                  当前已保存密钥：<code>{editingConfig?.key_masked}</code>
                  。如不需要更换密钥，可直接留空进入下一步。
                </p>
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
              下一步：选模型并测试
            </button>
          </footer>
        </div>
      )}

      {step === 3 && (
        <div className="wizard-body">
          <div className="card">
            <h3>选择要使用的模型（已为你选好推荐款）</h3>
            <div className="model-grid">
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
                      <div className="badges">
                        {model.badges.map((b) => (
                          <span key={b} className={`badge ${b === "推荐" ? "badge-accent" : ""}`}>
                            {b}
                          </span>
                        ))}
                      </div>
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

            <details className="advanced-box">
              <summary>换其他模型或自定义名称（可选）</summary>
              <div className="advanced-content">
                <div className="advanced-row">
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={fetchingModels}
                    onClick={handleRefreshModels}
                  >
                    {fetchingModels ? "正在刷新官网列表..." : "刷新官网最新模型列表"}
                  </button>
                  {fetchError && <span className="hint-warn-inline">{fetchError}</span>}
                </div>

                <label className="field-label" htmlFor="custom-model-input">
                  手动输入模型 ID（如火山方舟 ep- 接入点或新发布型号）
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
                    disabled={testing || saving}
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
