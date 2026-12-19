export type SimdFeature = "SSE4.2" | "AVX" | "AVX2" | "FMA" | "AVX-512F" | "NEON";

export interface CpuInfo {
  brand: string | null;
  vendor: string | null;
  architecture: string;
  physicalCores: number | null;
  logicalCores: number;
  baseFrequencyMhz: number | null;
  simd: SimdFeature[];
}

export interface SwapInfo {
  totalBytes: number;
  freeBytes: number;
}

export interface MemoryInfo {
  totalBytes: number;
  availableBytes: number;
  diskSwap: SwapInfo | null;
  // null where zram does not exist (non-Linux) or swap could not be read
  zramSwap: SwapInfo | null;
}

export type GpuVendor = "nvidia" | "amd" | "intel" | "other";
export type GpuMemoryType = "dedicated" | "shared" | "unknown";
export type GpuSource = "nvml" | "sysfs";

export interface GpuInfo {
  vendor: GpuVendor;
  name: string | null;
  memoryType: GpuMemoryType;
  vramTotalBytes: number | null;
  vramAvailableBytes: number | null;
  source: GpuSource;
  cuda: CudaSupport | null;
}

export interface CudaSupport {
  driverMajor: number | null;
  computeCapability: [number, number] | null;
}

export type DiskType = "ssd" | "hdd" | "unknown";

export interface DiskInfo {
  device: string;
  fileSystem: string;
  totalBytes: number;
  freeBytes: number;
  kind: DiskType;
  removable: boolean;
  mountPoints: string[];
  mapper: MapperInfo | null;
}

export interface MapperInfo {
  encrypted: boolean;
  backingDevices: string[];
}

export type HardwareSection = "cpu" | "memory" | "gpu" | "storage";

export interface SectionError {
  section: HardwareSection;
  message: string;
}

export interface HardwareInfo {
  cpu: CpuInfo | null;
  memory: MemoryInfo | null;
  gpus: GpuInfo[];
  disks: DiskInfo[];
  // null when the platform does not expose it
  power: PowerInfo | null;
  errors: SectionError[];
}

export interface PowerInfo {
  onAc: boolean | null;
  energyPreference: string | null;
  powerSaving: boolean;
}
