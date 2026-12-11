import type { AppErrorPayload, ProviderInfo } from "./api";

export type FriendlyAction = "open_billing" | "open_console" | "switch_provider" | "retry";

export interface FriendlyError {
  title: string;
  suggestion: string;
  action?: FriendlyAction;
  actionLabel?: string;
  actionUrl?: string;
}

export interface KeyHintMessage {
  text: string;
  canTrim?: boolean;
}

/**
 * 将后端稳定错误码翻译为小白能看懂、能操作的提示（PRD 4.1 错误提示对照表）。
 */
export function toFriendlyAiError(err: AppErrorPayload, provider?: ProviderInfo): FriendlyError {
  const needsOverseas =
    err.detail?.needs_overseas_network ?? provider?.needs_overseas_network ?? false;
  const billingUrl = err.detail?.billing_url ?? provider?.billing_url;
  const consoleUrl = err.detail?.console_url ?? provider?.console_url;

  switch (err.code) {
    case "ai.auth":
      return {
        title: "API Key 不正确或已失效",
        suggestion: "请检查是否完整复制了密钥（没有漏字符），或回官网重新创建一个新的 API Key。",
        action: consoleUrl ? "open_console" : undefined,
        actionLabel: "去官网重新获取",
        actionUrl: consoleUrl,
      };
    case "ai.insufficient_balance":
      return {
        title: "账户余额不足",
        suggestion: "这个服务商的账户额度已用完，充值少量余额（例如 10 元）后即可继续使用。",
        action: billingUrl ? "open_billing" : undefined,
        actionLabel: "打开充值页",
        actionUrl: billingUrl,
      };
    case "ai.model_not_found":
      return {
        title: "当前账号无法使用这个模型",
        suggestion: "请换一个推荐模型，或在服务商官网控制台确认该模型已开通。",
        action: consoleUrl ? "open_console" : undefined,
        actionLabel: "去官网查看模型权限",
        actionUrl: consoleUrl,
      };
    case "ai.rate_limited":
      return {
        title: "请求太频繁，被服务商限流了",
        suggestion: "请稍等几秒后再点一次重试。",
        action: "retry",
        actionLabel: "重试",
      };
    case "ai.network":
    case "ai.timeout":
      if (needsOverseas) {
        return {
          title: "连接不上服务商",
          suggestion:
            "该服务商在国内通常需要海外网络环境。你可以检查网络代理，或直接改用 DeepSeek、通义千问等国内直连服务商。",
          action: "switch_provider",
          actionLabel: "换一家国内服务商",
        };
      }
      return {
        title: "网络连接超时",
        suggestion: "请检查电脑网络连接是否正常，稍后重试。",
        action: "retry",
        actionLabel: "重试",
      };
    case "ai.server_error":
      return {
        title: "服务商服务器暂时出故障了",
        suggestion: "不是你的配置问题，请稍后再试，或临时换一家服务商。",
        action: "retry",
        actionLabel: "重试",
      };
    case "ai.content_filtered":
      return {
        title: "请求触发了服务商内容安全限制",
        suggestion: "请稍后重试或更换其他模型。",
        action: "retry",
        actionLabel: "重试",
      };
    case "ai.invalid_response": {
      const detail = err.message?.trim();
      return {
        title: "AI 返回结果格式异常",
        suggestion: detail
          ? `模型本次返回的内容不是完整的结构化数据（可能是输出过长被截断或格式有误）。点击「重试」通常即可恢复，也可尝试切换更稳定的模型。（详情：${detail}）`
          : "模型本次返回的内容不是完整的结构化数据（可能是输出过长被截断或格式有误）。点击「重试」通常即可恢复，也可尝试切换更稳定的模型。",
        action: "retry",
        actionLabel: "重试",
      };
    }
    case "secret.store_error":
      return {
        title: "无法从系统钥匙串读取已保存的 API Key",
        suggestion:
          "开发版或更新应用重新签名后，macOS 钥匙串可能会拒绝旧授权。请在「模型配置」点击对应模型的「编辑」，重新粘贴并保存一次 API Key 即可恢复。",
        action: "retry",
        actionLabel: "重试",
      };
    default:
      return {
        title: "连接测试没有通过",
        suggestion: err.message || "请检查 API Key 和模型名称后重试。",
        action: "retry",
        actionLabel: "重试",
      };
  }
}

export function describeKeyHint(
  hint: string | null,
  provider: ProviderInfo,
): KeyHintMessage | null {
  switch (hint) {
    case "key.contains_whitespace":
      return {
        text: "看起来多复制了空格或换行，要不要帮你一键去掉？",
        canTrim: true,
      };
    case "key.unexpected_prefix":
      return {
        text: `${provider.name} 的 API Key 通常以 "${provider.key_prefix ?? ""}" 开头，请确认是否复制完整（如确定无误仍可继续）。`,
      };
    default:
      return null;
  }
}

export function localKeyHint(key: string, keyPrefix: string | null): string | null {
  if (!key) {
    return null;
  }
  if (/\s/.test(key)) {
    return "key.contains_whitespace";
  }
  if (keyPrefix && !key.startsWith(keyPrefix)) {
    return "key.unexpected_prefix";
  }
  return null;
}
