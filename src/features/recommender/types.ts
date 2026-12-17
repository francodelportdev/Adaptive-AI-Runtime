export type PlanStatus = "comfortable" | "tight" | "exceedsRam" | "doesNotFit";
export type DeviceMode = "gpu" | "hybrid" | "cpu";

export type ReasonKey =
  | "weightsFromFileSize"
  | "contextAtModelMax"
  | "contextMaxUnknown"
  | "kvCacheLimitsContext"
  | "contextLimitedToKeepGpuLayers"
  | "layersTradedForContext"
  | "noDedicatedGpu"
  | "backendWithoutGpu"
  | "fullOffload"
  | "partialOffload"
  | "gpuTooSmall"
  | "fitsComfortably"
  | "tightFit"
  | "closeAppsToFit"
  | "exceedsRamMmap"
  | "doesNotFit"
  | "kvCacheSize"
  | "swapNotCounted"
  | "threadsFromPhysicalCores"
  | "threadsUnknown";

export type ReasonParam =
  | { type: "bytes"; value: number }
  | { type: "count"; value: number }
  | { type: "text"; value: string };

export interface Reason {
  key: ReasonKey;
  params: Record<string, ReasonParam>;
}

export interface RamUsage {
  budgetBytes: number;
  budgetIfClosedBytes: number;
  weightsBytes: number;
  kvBytes: number;
  overheadBytes: number;
}

export interface VramUsage {
  budgetBytes: number;
  weightsBytes: number;
  kvBytes: number;
  overheadBytes: number;
}

export interface Plan {
  status: PlanStatus;
  deviceMode: DeviceMode;
  gpuLayers: number;
  totalLayers: number;
  contextSize: number;
  maxContextSize: number | null;
  threads: number | null;
  requiresClosingApps: boolean;
  weightsFromFileSize: boolean;
  memory: { ram: RamUsage; vram: VramUsage | null };
  reasons: Reason[];
}

export const RECOMMEND_ERROR_KINDS = [
  "model",
  "missingMetadata",
  "hardwareUnavailable",
  "invalidContext",
  "task",
] as const;
export type RecommendErrorKind = (typeof RECOMMEND_ERROR_KINDS)[number];
