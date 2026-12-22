export interface MachineSummary {
  logicalCores: number | null;
  ramTotalBytes: number;
  // The GPU plans would use; null without dedicated VRAM
  gpuName: string | null;
  vramTotalBytes: number | null;
  // Billions of parameters at 4 bits per weight, rounded down to a usual model size
  denseBillions: number | null;
  denseLimitedBy: "memory" | "speed";
  moeBillions: number | null;
  speedMeasured: boolean;
  powerSaving: string | null;
  modelsDiskFreeBytes: number | null;
}
