import type { CpuInfo, GpuInfo, SimdFeature } from "./types";

const X86_SIMD: readonly SimdFeature[] = ["SSE4.2", "AVX", "AVX2", "FMA", "AVX-512F"];
const ARM_SIMD: readonly SimdFeature[] = ["NEON"];

// Mirrors the planner: only the dedicated GPU with the most free VRAM is used
export function inferenceGpu(gpus: GpuInfo[]): GpuInfo | null {
  return gpus.reduce<GpuInfo | null>((best, gpu) => {
    if (gpu.memoryType !== "dedicated" || gpu.vramAvailableBytes === null) return best;
    return gpu.vramAvailableBytes > (best?.vramAvailableBytes ?? -1) ? gpu : best;
  }, null);
}

// Features the detector checks on this architecture, including the ones that are missing
export function checkedSimd(cpu: CpuInfo): SimdFeature[] {
  const isArm = cpu.architecture === "aarch64" || cpu.architecture === "arm64";
  const isX86 = cpu.architecture === "x86_64" || cpu.architecture === "x86";
  const known = isArm ? ARM_SIMD : isX86 ? X86_SIMD : [];
  return [...new Set([...known, ...cpu.simd])];
}
