import type { Plan } from "../recommender/types";

export type QuantizationSource = "fileType" | "tensorTypes";

export interface Quantization {
  name: string;
  source: QuantizationSource;
}

export interface ModelInfo {
  filePath: string;
  fileSizeBytes: number;
  ggufVersion: number;
  name: string | null;
  architecture: string | null;
  parameterCount: number | null;
  quantization: Quantization | null;
  contextLength: number | null;
  blockCount: number | null;
  embeddingLength: number | null;
  headCount: number | null;
  headCountKv: number | null;
  keyLength: number | null;
  valueLength: number | null;
  vocabSize: number | null;
  tensorCount: number;
}

export interface KvCacheEstimate {
  contextSize: number;
  bytes: number | null;
}

export interface ModelAnalysis {
  info: ModelInfo;
  kvCache: KvCacheEstimate[];
}

export const MODEL_ERROR_KINDS = [
  "notGguf",
  "unsupportedVersion",
  "truncated",
  "corrupt",
  "io",
  "task",
] as const;
export type ModelErrorKind = (typeof MODEL_ERROR_KINDS)[number];

export interface ModelError {
  kind: ModelErrorKind;
  message: string;
}

export interface ModelOrigin {
  repo: string;
  revision: string;
  quant: string;
}

export interface ModelEntry {
  id: string;
  path: string;
  source: "library" | "external";
  sizeBytes: number | null;
  modifiedUnix: number | null;
  // Set for models downloaded from Hugging Face
  origin: ModelOrigin | null;
}

export interface ModelOverview {
  id: string;
  name: string | null;
  quantization: string | null;
  // null when the file could not be read
  plan: Plan | null;
}

export interface RemovedModel {
  fileDeleted: boolean;
  freedBytes: number;
}

export const LIBRARY_ERROR_KINDS = [
  "notFound",
  "notGguf",
  "loaded",
  "locked",
  "busy",
  "notDownloaded",
  "io",
] as const;
export type LibraryErrorKind = (typeof LIBRARY_ERROR_KINDS)[number];

export interface LibraryErrorInfo {
  kind: LibraryErrorKind | "unknown";
  message: string | null;
}
