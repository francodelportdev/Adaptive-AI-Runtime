import type { Plan, PlanStatus } from "../recommender/types";

export type Gate = "open" | "auto" | "manual";

export interface RepoSummary {
  id: string;
  downloads: number;
  likes: number;
  license: string | null;
  gated: Gate;
  lastModified: string | null;
  parameterCount: number | null;
  architecture: string | null;
  // null when neither the architecture nor the name tells
  moe: boolean | null;
}

export const SEARCH_SORTS = ["downloads", "likes", "lastModified"] as const;
export type SearchSort = (typeof SEARCH_SORTS)[number];

// Applied by Hugging Face itself
export interface SearchFilters {
  sort: SearchSort;
  license: string | null;
  minParameters: number | null;
  maxParameters: number | null;
}

export const USE_CASES = ["chat", "coding", "reasoning", "lightweight"] as const;
export type UseCase = (typeof USE_CASES)[number];

export interface CuratedModel {
  repo: string;
  use: UseCase;
  parameters: number;
  moe: boolean;
}

// How one representative quantization of a repo would run here
export interface QuickPlan {
  repo: string;
  quant: string | null;
  sizeBytes: number | null;
  plan: Plan | null;
  error: HfError | null;
  // Runs from memory with a context worth using
  fits: boolean;
  incompatible: boolean;
}

export interface CuratedPick {
  model: CuratedModel;
  quick: QuickPlan;
}

export const QUALITY_TIERS = [
  "original",
  "nearOriginal",
  "high",
  "balanced",
  "low",
  "veryLow",
  "unknown",
] as const;
export type QualityTier = (typeof QUALITY_TIERS)[number];

export const HF_ERROR_KINDS = [
  "rateLimited",
  "gated",
  "notFound",
  "invalidToken",
  "http",
  "network",
  "invalidResponse",
  "headerTooLarge",
  "notGguf",
  "unsupportedVersion",
  "unsupportedQuantization",
  "corrupt",
  "quantNotFound",
  "diskSpace",
  "checksumMismatch",
  "busy",
  "cancelled",
  "model",
  "plan",
  "library",
  "keyring",
  "settings",
  "io",
] as const;
export type HfErrorKind = (typeof HF_ERROR_KINDS)[number];

export interface HfError {
  kind: HfErrorKind | "unknown";
  message: string | null;
  // Where to accept a gated repo's license
  url: string | null;
  retryAfterSecs: number | null;
}

export interface QuantPlan {
  quant: string;
  quality: QualityTier;
  sizeBytes: number;
  fileCount: number;
  // Weights read per generated token
  bytesPerToken: number | null;
  // Higher is better
  qualityRank: number;
  // null when a tier the plan uses was not measured
  estimatedTokensPerSecond: number | null;
  plan: Plan | null;
  error: HfError | null;
}

export interface RepoPlans {
  id: string;
  revision: string;
  url: string;
  license: string | null;
  gated: Gate;
  downloads: number;
  likes: number;
  architecture: string | null;
  parameterCount: number | null;
  quants: QuantPlan[];
  recommendations: Record<QuantPriority, Recommendation | null>;
  priority: QuantPriority;
  recommended: string | null;
  bandwidth: MeasuredBandwidth | null;
  accessError: HfError | null;
  // The largest context any quant fits with, when all stay below the useful minimum
  smallContextOnly: number | null;
  // Every file failed in a way llama.cpp cannot load
  incompatible: boolean;
  // Set when only quants below this tier fit, so nothing is recommended as balanced
  balancedFloor: QualityTier | null;
}

export const QUANT_PRIORITIES = ["speed", "balanced", "quality", "context"] as const;
export type QuantPriority = (typeof QUANT_PRIORITIES)[number];

export type Rule =
  | { kind: "fastest" }
  | { kind: "keepsSpeed"; minSpeedSharePercent: number }
  | { kind: "balanced"; ceiling: string }
  | { kind: "bestQuality" }
  | { kind: "bestQualitySlow" }
  | { kind: "largestContext" };

export interface Tradeoff {
  comparedTo: string;
  quality: "higher" | "same" | "lower";
  // Negative is slower
  speedChangePercent: number;
  contextSize: number;
  comparedContextSize: number;
}

export interface Recommendation {
  quant: string;
  quality: QualityTier;
  status: PlanStatus;
  rule: Rule;
  tradeoff: Tradeoff | null;
}

export interface MeasuredBandwidth {
  bytesPerSecond: number;
  bytesPerToken: number;
  tokensPerSecond: number;
}
export type DownloadPhase = "checking" | "downloading" | "reconnecting" | "verifying" | "done";

export interface DownloadProgress {
  id: string;
  repo: string;
  quant: string;
  phase: DownloadPhase;
  receivedBytes: number;
  totalBytes: number;
  // Averaged over a few seconds; null until there is enough to measure
  bytesPerSec: number | null;
  reconnect: { attempt: number; maxAttempts: number } | null;
}

export interface PartialDownload {
  id: string;
  repo: string;
  quant: string;
  revision: string;
  receivedBytes: number;
  totalBytes: number;
}
