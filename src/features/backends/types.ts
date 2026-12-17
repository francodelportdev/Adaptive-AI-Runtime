export type ChoiceReason =
  | "nvidiaCuda"
  | "nvidiaVulkanFallback"
  | "dedicatedGpuVulkan"
  | "appleMetal"
  | "integratedGpuCpu"
  | "noGpuCpu"
  | "gpuBuildUnavailable";

export interface VariantInfo {
  id: string;
  sizeBytes: number;
  hasChecksum: boolean;
  needsVendorRuntime: boolean;
}

export interface BackendCatalog {
  build: number;
  publishedAt: string | null;
  recommended: string;
  reason: ChoiceReason;
  variants: VariantInfo[];
  activeBuild: number | null;
  updateAvailable: boolean;
}

export interface InstalledBackend {
  id: string;
  build: number;
  variant: string;
  dir: string;
  serverPath: string;
  installedAtUnix: number;
  checksumVerified: boolean;
  devices: string[] | null;
}

export interface BackendRegistry {
  active: string | null;
  previous: string | null;
  installed: InstalledBackend[];
}

export interface InstallProgress {
  variant: string;
  phase: "downloading" | "extracting" | "validating";
  receivedBytes: number;
  totalBytes: number;
}

export const BACKEND_ERROR_KINDS = [
  "network",
  "rateLimited",
  "noMatchingAsset",
  "checksumMismatch",
  "extractionFailed",
  "validationFailed",
  "cancelled",
  "busy",
  "inUse",
  "notInstalled",
  "io",
] as const;
export type BackendErrorKind = (typeof BACKEND_ERROR_KINDS)[number];

export interface BackendErrorInfo {
  kind: BackendErrorKind | "unknown";
  message: string | null;
}
