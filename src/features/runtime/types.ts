export type RuntimeState = "stopped" | "starting" | "loading" | "ready" | "error";

export const RUNTIME_ERROR_KINDS = [
  "backendNotFound",
  "backendInvalid",
  "planDoesNotFit",
  "plan",
  "outOfMemory",
  "modelLoadFailed",
  "portInUse",
  "exitedUnexpectedly",
  "healthTimeout",
  "benchmarkRunning",
  "locked",
  "notRunning",
  "http",
  "settings",
  "io",
] as const;
export type RuntimeErrorKind = (typeof RUNTIME_ERROR_KINDS)[number];

export interface RuntimeErrorPayload {
  kind: RuntimeErrorKind;
  message: string;
}

export interface LoadedModel {
  name: string;
  path: string;
  contextSize: number;
  gpuLayers: number;
  threads: number | null;
}

export interface RuntimeStatus {
  state: RuntimeState;
  model: LoadedModel | null;
  port: number | null;
  error: RuntimeErrorPayload | null;
}

export interface LogLine {
  stream: "stdout" | "stderr";
  text: string;
}

export interface BackendInfo {
  path: string;
  source: "settings" | "managed" | "systemPath";
  build: number | null;
  commit: string | null;
}

export type ChatRole = "system" | "user" | "assistant";

export interface ChatMessagePayload {
  role: ChatRole;
  content: string;
}

export interface Timings {
  promptTokens: number;
  promptTokensPerSecond: number;
  generatedTokens: number;
  generatedTokensPerSecond: number;
}

export type ChatEvent =
  | { event: "token"; data: { text: string } }
  | { event: "done"; data: { finishReason: string | null; timings: Timings | null } }
  | { event: "cancelled" };
