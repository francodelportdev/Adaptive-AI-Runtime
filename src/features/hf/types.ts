import type { Plan, PlanStatus } from "../recommender/types";

export type Gate = "open" | "auto" | "manual";

export interface RepoSummary {
  id: string;
  downloads: number;
  likes: number;
  license: string | null;
  gated: Gate;
  lastModified: string | null;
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
  // Higher is better
  qualityRank: number;
  // Only on the CPU, estimated from a measured bandwidth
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
  recommended: string | null;
  reason: RecommendationReason | null;
  bandwidth: MeasuredBandwidth | null;
  accessError: HfError | null;
}

export type RecommendationReason =
  | {
      kind: "keepsSpeed";
      status: PlanStatus;
      fastest: string;
      speedSharePercent: number;
      minSpeedSharePercent: number;
    }
  | { kind: "balanced"; status: PlanStatus; ceiling: string };

export interface MeasuredBandwidth {
  bytesPerSecond: number;
  modelBytes: number;
  tokensPerSecond: number;
}

export type DownloadPhase = "checking" | "downloading" | "verifying" | "done";

export interface DownloadProgress {
  id: string;
  repo: string;
  quant: string;
  phase: DownloadPhase;
  receivedBytes: number;
  totalBytes: number;
}

export interface PartialDownload {
  id: string;
  repo: string;
  quant: string;
  revision: string;
  receivedBytes: number;
  totalBytes: number;
}
