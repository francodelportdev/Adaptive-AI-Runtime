import { type Channel, invoke } from "@tauri-apps/api/core";
import type { BackendCatalog, BackendRegistry } from "../features/backends/types";
import type { BackendComparison, ThreadBenchmark } from "../features/benchmark/types";
import type { LocalApiSettings, LocalApiStatus } from "../features/localApi/types";
import type { HardwareInfo } from "../features/hardware/types";
import type { ModelAnalysis } from "../features/models/types";
import type { Plan } from "../features/recommender/types";
import type {
  BackendInfo,
  ChatEvent,
  ChatMessagePayload,
  LogLine,
  RuntimeStatus,
} from "../features/runtime/types";

// Register each Rust command here as `name: { args; result }`
export interface Commands {
  get_hardware_info: { args: undefined; result: HardwareInfo };
  analyze_model: { args: { path: string }; result: ModelAnalysis };
  recommend_plan: { args: { modelPath: string }; result: Plan };
  evaluate_plan: { args: { modelPath: string; contextSize: number }; result: Plan };
  get_backend_catalog: { args: { refresh: boolean }; result: BackendCatalog };
  get_installed_backends: { args: undefined; result: BackendRegistry };
  install_backend: { args: { variant: string; activate: boolean }; result: BackendRegistry };
  cancel_backend_install: { args: undefined; result: null };
  set_active_backend: { args: { id: string }; result: BackendRegistry };
  uninstall_backend: { args: { id: string }; result: BackendRegistry };
  benchmark_threads: { args: { modelPath: string }; result: ThreadBenchmark };
  compare_backend: { args: { id: string; modelPath: string }; result: BackendComparison };
  cancel_benchmark: { args: undefined; result: null };
  get_local_api: { args: undefined; result: LocalApiStatus };
  set_local_api: { args: { settings: LocalApiSettings }; result: LocalApiStatus };
  get_backend: { args: undefined; result: BackendInfo };
  get_custom_backend_path: { args: undefined; result: string | null };
  set_backend_path: { args: { path: string | null }; result: BackendInfo };
  start_runtime: { args: { modelPath: string; contextSize: number }; result: RuntimeStatus };
  stop_runtime: { args: undefined; result: RuntimeStatus };
  get_runtime_status: { args: undefined; result: RuntimeStatus };
  get_runtime_logs: { args: undefined; result: LogLine[] };
  chat_send: {
    args: { messages: ChatMessagePayload[]; onEvent: Channel<ChatEvent> };
    result: null;
  };
  cancel_chat: { args: undefined; result: null };
}

type CommandName = keyof Commands & string;
type CommandDef = { args: Record<string, unknown> | undefined; result: unknown };
type Def<K extends CommandName> = Commands[K] extends CommandDef ? Commands[K] : never;

export function invokeCommand<K extends CommandName>(
  command: K,
  ...args: Def<K>["args"] extends undefined ? [] : [Def<K>["args"]]
): Promise<Def<K>["result"]> {
  return invoke<Def<K>["result"]>(command, args[0]);
}

// Tauri rejects with whatever the command serialized as its error
export function getErrorMessage(error: unknown): string | null {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (typeof error === "object" && error !== null && "message" in error) {
    const { message } = error;
    if (typeof message === "string") return message;
  }
  return null;
}
