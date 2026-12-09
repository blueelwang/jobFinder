import { invoke } from "@tauri-apps/api/core";

export interface ProviderInfo {
  id: string;
  name: string;
  group: "domestic" | "foreign";
  protocol: "openai_compat" | "anthropic" | "gemini";
  base_url: string;
  console_url: string;
  key_prefix: string | null;
  badges: string[];
  needs_overseas_network: boolean;
  order: number;
  priority: "p0" | "p1";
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

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function fetchAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
