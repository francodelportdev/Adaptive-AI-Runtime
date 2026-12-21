import type { DiskType } from "../hardware/types";

export type PlanStatus = "comfortable" | "tight" | "runsFromDisk" | "exceedsRam" | "doesNotFit";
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
  | "threadsMeasured"
  | "threadsFromPhysicalCores"
  | "threadsUnknown"
  | "cpuPowerSaving"
  | "expertsSplit"
  | "sharedPartlyOnGpu"
  | "backendWithoutExpertPlacement"
  | "runsFromDisk"
  | "diskSpeedMeasured"
  | "diskSpeedUnknown"
  | "contextLeavesRamForExperts";

export type ReasonParam =
  | { type: "bytes"; value: number }
  | { type: "count"; value: number }
  | { type: "speed"; value: number }
  | { type: "text"; value: string }
  | { type: "disk"; value: DiskType };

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

export interface Tier {
  weightsBytes: number;
  // Routed experts, included in weightsBytes
  expertBytes: number;
  bytesPerToken: number;
  // null when it was not measured on this computer
  bytesPerSecond: number | null;
}

export interface Tiers {
  vram: Tier | null;
  ram: Tier;
  // Only for mixture-of-experts models larger than memory
  disk: Tier | null;
  diskType: DiskType;
}

export type UsabilityLevel = "interactive" | "usable" | "slow" | "batchOnly";

export interface Usability {
  level: UsabilityLevel;
  replyTokens: number;
  replySeconds: number;
}

export interface Plan {
  status: PlanStatus;
  deviceMode: DeviceMode;
  gpuLayers: number;
  totalLayers: number;
  // null for dense models
  gpuExpertLayers: number | null;
  contextSize: number;
  maxContextSize: number | null;
  threads: number | null;
  // False when the count is only a rule of thumb
  threadsMeasured: boolean;
  // From the measured speed of every tier in use; null when one was not measured
  estimatedTokensPerSecond: number | null;
  // Present whenever there is an estimate
  usability: Usability | null;
  // Weights read per generated token: less than the file for mixture-of-experts models
  bytesPerToken: number;
  requiresClosingApps: boolean;
  weightsFromFileSize: boolean;
  memory: { ram: RamUsage; vram: VramUsage | null };
  tiers: Tiers;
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
