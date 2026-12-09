import { useState } from "react";
import {
  aiDeleteConfig,
  aiSetDefaultConfig,
  aiTestConnection,
  normalizeAppError,
  openExternalUrl,
  type AiConfigRecord,
  type AppErrorPayload,
  type ConfigStatus,
  type ProviderInfo,
} from "../../lib/api";
import { toFriendlyAiError } from "../../lib/ai-errors";

interface ModelSettingsProps {
  providers: ProviderInfo[];
  configs: AiConfigRecord[];
  onConfigsChange: (next: AiConfigRecord[]) => void;
  onRefresh: () => Promise<void>;
  onAddNew: () => void;
  onEdit: (config: AiConfigRecord) => void;
}

const STATUS_META: Record<ConfigStatus, { label: string; className: string }> = {
  ok: { label: "正常", className: "status-ok" },
  untested: { label: "未测试", className: "status-muted" },
  auth_failed: { label: "Key 失效", className: "status-error" },
  insufficient_balance: { label: "余额不足", className: "status-warn" },
  error: { label: "连接异常", className: "status-error" },
};

export function ModelSettings({
  providers,
  configs,
  onConfigsChange,
  onRefresh,
  onAddNew,
  onEdit,
}: ModelSettingsProps) {
  const [testingId, setTestingId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{
    configId: string;
    ok?: string;
    err?: AppErrorPayload;
  } | null>(null);

  const findProvider = (providerId: string) => providers.find((p) => p.id === providerId);

  const handleSetDefault = async (configId: string) => {
    setFeedback(null);
    try {
      const updated = await aiSetDefaultConfig(configId);
      onConfigsChange(updated);
    } catch (err) {
      setFeedback({ configId, err: normalizeAppError(err) });
    }
  };

  const handleTest = async (config: AiConfigRecord) => {
    setTestingId(config.id);
    setFeedback(null);
    try {
      const res = await aiTestConnection({
        provider_id: config.provider_id,
        model_id: config.model_id,
        config_id: config.id,
      });
      await onRefresh();
      setFeedback({ configId: config.id, ok: `连接正常（耗时 ${res.latency_ms} ms）` });
    } catch (err) {
      await onRefresh();
      setFeedback({ configId: config.id, err: normalizeAppError(err) });
    } finally {
      setTestingId(null);
    }
  };

  const handleDelete = async (configId: string) => {
    setFeedback(null);
    try {
      const remaining = await aiDeleteConfig(configId);
      setConfirmDeleteId(null);
      onConfigsChange(remaining);
    } catch (err) {
      setFeedback({ configId, err: normalizeAppError(err) });
    }
  };

  return (
    <section className="settings-page" aria-label="模型管理">
      <header className="page-header">
        <div>
          <h2>模型配置管理</h2>
          <p className="muted">
            管理已保存的 AI 服务商与默认模型；所有分析功能默认使用标记为「当前默认」的模型
          </p>
        </div>
        <button type="button" className="btn btn-primary" onClick={onAddNew}>
          + 添加模型
        </button>
      </header>

      {configs.length === 0 ? (
        <div className="card empty-state">
          <h3>还没有配置任何 AI 模型</h3>
          <p className="muted">配置好模型后即可使用简历诊断、岗位匹配分析、能力标签和能力测验。</p>
          <button type="button" className="btn btn-primary" onClick={onAddNew}>
            立即配置（约 3 分钟）
          </button>
        </div>
      ) : (
        <ul className="config-list">
          {configs.map((cfg) => {
            const provider = findProvider(cfg.provider_id);
            const statusMeta = STATUS_META[cfg.status] ?? STATUS_META.untested;
            const isTesting = testingId === cfg.id;
            const itemFeedback = feedback?.configId === cfg.id ? feedback : null;
            const friendlyErr = itemFeedback?.err
              ? toFriendlyAiError(itemFeedback.err, provider)
              : null;

            return (
              <li key={cfg.id} className={`card config-item ${cfg.is_default ? "is-default" : ""}`}>
                <div className="config-main">
                  <div className="config-title-row">
                    <strong>{cfg.display_name}</strong>
                    {cfg.is_default && <span className="badge badge-accent">当前默认</span>}
                    <span className={`badge ${statusMeta.className}`}>{statusMeta.label}</span>
                  </div>
                  <div className="config-meta">
                    <span>
                      模型：<code>{cfg.model_id}</code>
                    </span>
                    <span>
                      密钥：<code>{cfg.key_masked}</code>
                    </span>
                    {cfg.custom_base_url && (
                      <span>
                        中转地址：<code>{cfg.custom_base_url}</code>
                      </span>
                    )}
                    {cfg.custom_protocol && (
                      <span>
                        协议：<code>{cfg.custom_protocol}</code>
                      </span>
                    )}
                  </div>
                </div>

                <div className="config-actions">
                  {!cfg.is_default && (
                    <button
                      type="button"
                      className="btn btn-secondary"
                      onClick={() => handleSetDefault(cfg.id)}
                    >
                      设为默认
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={isTesting}
                    onClick={() => handleTest(cfg)}
                  >
                    {isTesting ? "测试中..." : "测试连接"}
                  </button>
                  <button type="button" className="btn btn-ghost" onClick={() => onEdit(cfg)}>
                    编辑
                  </button>

                  {confirmDeleteId === cfg.id ? (
                    <div className="confirm-inline">
                      <button
                        type="button"
                        className="btn btn-danger"
                        onClick={() => handleDelete(cfg.id)}
                      >
                        确认删除
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        onClick={() => setConfirmDeleteId(null)}
                      >
                        取消
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-ghost btn-danger-text"
                      onClick={() => setConfirmDeleteId(cfg.id)}
                    >
                      删除
                    </button>
                  )}
                </div>

                {itemFeedback?.ok && (
                  <p className="inline-ok" role="status">
                    ✅ {itemFeedback.ok}
                  </p>
                )}

                {friendlyErr && (
                  <div className="inline-err" role="alert">
                    <span>
                      ❌ {friendlyErr.title}：{friendlyErr.suggestion}
                    </span>
                    {friendlyErr.actionUrl && friendlyErr.actionLabel && (
                      <button
                        type="button"
                        className="btn btn-link"
                        onClick={() => void openExternalUrl(friendlyErr.actionUrl!)}
                      >
                        {friendlyErr.actionLabel} ↗
                      </button>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}

      <p className="privacy-note">
        🔒 隐私承诺：你的 API Key
        仅保存在本机系统钥匙串中，界面上只显示掩码，不会上传到任何第三方服务器。
      </p>
    </section>
  );
}
