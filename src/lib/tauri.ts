import { type Channel, invoke } from "@tauri-apps/api/core";
import type { BackendCatalog, BackendRegistry } from "../features/backends/types";
import type { BackendComparison, DiskBenchmark, SavedComparison, ThreadBenchmark } from "../features/benchmark/types";
import type { LocalApiSettings, LocalApiStatus } from "../features/localApi/types";
import type { HardwareInfo } from "../features/hardware/types";
import type {
  DownloadProgress,
  PartialDownload,
  CuratedModel,
  CuratedPick,
  QuantPriority,
  QuickPlan,
  RepoPlans,
  RepoSummary,
  SearchFilters,
} from "../features/hf/types";
import type { MachineSummary } from "../features/dashboard/types";
import type { ModelAnalysis, ModelEntry, ModelOverview, RemovedModel } from "../features/models/types";
import type { Plan } from "../features/recommender/types";
import type {
  BackendInfo,
  ChatEvent,
  ChatMessagePayload,
  LogLine,
  RuntimeStatus,
} from "../features/runtime/types";

// A file chosen in a native dialog; commands receive its id, never a typed path
export interface PickedFile {
  id: string;
  name: string;
  path: string;
}

// Register each Rust command here as `name: { args; result }`
export interface Commands {
  get_hardware_info: { args: undefined; result: HardwareInfo };
  pick_model_file: { args: undefined; result: PickedFile | null };
  pick_backend_file: { args: undefined; result: PickedFile | null };
  analyze_model: { args: { fileId: string }; result: ModelAnalysis };
  analyze_library_model: { args: { modelPath: string }; result: ModelAnalysis };
  recommend_plan: { args: { modelPath: string }; result: Plan };
  evaluate_plan: { args: { modelPath: string; contextSize: number }; result: Plan };
  get_backend_catalog: { args: { refresh: boolean }; result: BackendCatalog };
  get_installed_backends: { args: undefined; result: BackendRegistry };
  install_backend: { args: { variant: string; activate: boolean; allowUnverified: boolean }; result: BackendRegistry };
  cancel_backend_install: { args: undefined; result: null };
  set_active_backend: { args: { id: string }; result: BackendRegistry };
  uninstall_backend: { args: { id: string }; result: BackendRegistry };
  benchmark_threads: { args: { modelPath: string }; result: ThreadBenchmark };
  benchmark_disk: { args: { filePath: string }; result: DiskBenchmark };
  compare_backend: { args: { id: string; modelPath: string }; result: BackendComparison };
  get_backend_comparisons: { args: undefined; result: SavedComparison[] };
  cancel_benchmark: { args: undefined; result: null };
  get_local_api: { args: undefined; result: LocalApiStatus };
  set_local_api: { args: { settings: LocalApiSettings }; result: LocalApiStatus };
  get_backend: { args: undefined; result: BackendInfo };
  get_custom_backend_path: { args: undefined; result: string | null };
  set_backend_path: { args: { fileId: string | null }; result: BackendInfo };
  start_runtime: { args: { modelPath: string; contextSize: number }; result: RuntimeStatus };
  stop_runtime: { args: undefined; result: RuntimeStatus };
  get_runtime_status: { args: undefined; result: RuntimeStatus };
  get_runtime_logs: { args: undefined; result: LogLine[] };
  chat_send: {
    args: { messages: ChatMessagePayload[]; onEvent: Channel<ChatEvent> };
    result: null;
  };
  cancel_chat: { args: undefined; result: null };
  list_models: { args: undefined; result: ModelEntry[] };
  get_model_overviews: { args: undefined; result: ModelOverview[] };
  // Deletes downloaded models; registered files are only forgotten
  remove_model: { args: { id: string }; result: RemovedModel };
  hf_search: { args: { query: string; filters: SearchFilters }; result: RepoSummary[] };
  // Plans one representative quantization per repo, enough to tell whether it fits
  hf_quick_plans: { args: { repos: string[] }; result: QuickPlan[] };
  hf_curated: { args: undefined; result: CuratedModel[] };
  hf_curated_picks: { args: undefined; result: CuratedPick[] };
  get_machine_summary: { args: undefined; result: MachineSummary };
  hf_plans: { args: { repo: string }; result: RepoPlans };
  hf_download: { args: { repo: string; quant: string }; result: ModelEntry };
  hf_resume: { args: { id: string }; result: ModelEntry };
  hf_cancel_download: { args: undefined; result: null };
  hf_active_download: { args: undefined; result: DownloadProgress | null };
  hf_partial_downloads: { args: undefined; result: PartialDownload[] };
  hf_discard_download: { args: { id: string }; result: null };
  get_hf_token_status: { args: undefined; result: boolean };
  set_hf_token: { args: { token: string | null }; result: boolean };
  get_quant_priority: { args: undefined; result: QuantPriority };
  set_quant_priority: { args: { priority: QuantPriority }; result: null };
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
