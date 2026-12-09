import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

export interface ModelOption {
  id: string;
  name: string;
  badges: string[];
  estimated_cost_hint: string | null;
  recommended: boolean;
}

export interface ProviderInfo {
  id: string;
  name: string;
  description: string;
  group: "domestic" | "foreign";
  protocol: "openai_compat" | "anthropic" | "gemini";
  base_url: string;
  console_url: string;
  billing_url: string;
  key_prefix: string | null;
  badges: string[];
  needs_overseas_network: boolean;
  order: number;
  priority: "p0" | "p1";
  tutorial_steps: string[];
  models: ModelOption[];
}

export type ConfigStatus = "untested" | "ok" | "auth_failed" | "insufficient_balance" | "error";

export interface AiConfigRecord {
  id: string;
  provider_id: string;
  display_name: string;
  model_id: string;
  key_masked: string;
  is_default: boolean;
  status: ConfigStatus;
  last_tested_at: number | null;
  custom_base_url: string | null;
  created_at: number;
  updated_at: number;
}

export interface SourceDescriptor {
  id: string;
  name: string;
  login_url: string;
  enabled_in_mvp: boolean;
}

export interface AppInfo {
  name: string;
  version: string;
  providers: ProviderInfo[];
  sources: SourceDescriptor[];
}

export interface ValidateKeyResult {
  hint: string | null;
}

export interface TestResult {
  latency_ms: number;
  model: string;
}

export interface AppErrorDetail {
  provider_id?: string;
  billing_url?: string;
  console_url?: string;
  needs_overseas_network?: boolean;
}

export interface AppErrorPayload {
  code: string;
  message: string;
  detail?: AppErrorDetail;
}

export interface FetchModelsInput {
  provider_id: string;
  api_key?: string;
  config_id?: string;
}

export interface TestConnectionInput {
  provider_id: string;
  model_id: string;
  api_key?: string;
  config_id?: string;
}

export interface SaveConfigInput {
  id?: string;
  provider_id: string;
  display_name?: string;
  model_id: string;
  api_key?: string;
  set_default?: boolean;
  tested_ok?: boolean;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function normalizeAppError(err: unknown): AppErrorPayload {
  if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
    const obj = err as Record<string, unknown>;
    return {
      code: String(obj.code),
      message: String(obj.message),
      detail:
        typeof obj.detail === "object" && obj.detail !== null
          ? (obj.detail as AppErrorDetail)
          : undefined,
    };
  }
  if (err instanceof Error) {
    return { code: "core.internal", message: err.message };
  }
  return { code: "core.internal", message: String(err) };
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url.startsWith("https://")) {
    throw new Error("仅允许打开 https:// 链接");
  }
  if (isTauriRuntime()) {
    await openUrl(url);
  } else if (typeof window !== "undefined") {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function fetchAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

export async function aiListProviders(): Promise<ProviderInfo[]> {
  return invoke<ProviderInfo[]>("ai_list_providers");
}

export async function aiListConfigs(): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_list_configs");
}

export async function aiValidateKeyFormat(
  providerId: string,
  apiKey: string,
): Promise<ValidateKeyResult> {
  return invoke<ValidateKeyResult>("ai_validate_key_format", {
    providerId,
    apiKey,
  });
}

export async function aiFetchModels(input: FetchModelsInput): Promise<ModelOption[]> {
  return invoke<ModelOption[]>("ai_fetch_models", { input });
}

export async function aiTestConnection(input: TestConnectionInput): Promise<TestResult> {
  return invoke<TestResult>("ai_test_connection", { input });
}

export async function aiSaveConfig(input: SaveConfigInput): Promise<AiConfigRecord> {
  return invoke<AiConfigRecord>("ai_save_config", { input });
}

export async function aiSetDefaultConfig(configId: string): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_set_default_config", { configId });
}

export async function aiDeleteConfig(configId: string): Promise<AiConfigRecord[]> {
  return invoke<AiConfigRecord[]>("ai_delete_config", { configId });
}
