import type { DiskType } from "../hardware/types";

export interface BenchmarkProgress {
  completed: number;
  total: number;
}

export interface BenchmarkResult {
  threads: number;
  gpuLayers: number;
  promptTokensPerSecond: number;
  generationTokensPerSecond: number;
}

export interface ThreadBenchmark {
  bestThreads: number;
  saved: boolean;
  results: BenchmarkResult[];
}

export interface DiskBenchmark {
  device: string;
  fileSystem: string;
  diskType: DiskType;
  encrypted: boolean;
  sequentialBytesPerSecond: number;
  randomBytesPerSecond: number;
}

export interface BackendBenchmark {
  // null for a custom path or a server found on the system PATH
  id: string | null;
  variant: string | null;
  build: number | null;
  result: BenchmarkResult;
}

export interface BackendComparison {
  active: BackendBenchmark;
  candidate: BackendBenchmark;
  verdict: "activeFaster" | "candidateFaster" | "similar";
}

// The last result for each pair of variants on this machine
export interface SavedComparison extends BackendComparison {
  model: string;
  measuredAtUnix: number;
}

export const BENCHMARK_ERROR_KINDS = [
  "modelLoaded",
  "busy",
  "cancelled",
  "unavailable",
  "failed",
  "timedOut",
  "invalidThreads",
  "diskUnknown",
  "fileTooSmall",
  "cacheNotAvoided",
  "plan",
  "backend",
  "io",
] as const;
export type BenchmarkErrorKind = (typeof BENCHMARK_ERROR_KINDS)[number];

export interface BenchmarkErrorInfo {
  kind: BenchmarkErrorKind | "unknown";
  message: string | null;
}
