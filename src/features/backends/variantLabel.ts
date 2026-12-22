// Product names, the same in every language
const BACKEND_NAMES: Record<string, string> = {
  cpu: "CPU",
  cuda: "CUDA",
  metal: "Metal",
  opencl: "OpenCL",
  openvino: "OpenVINO",
  rocm: "ROCm",
  sycl: "SYCL",
  vulkan: "Vulkan",
};

// "cuda-12.8" becomes "CUDA 12.8"
export function variantLabel(id: string): string {
  const [backend = id, ...version] = id.split("-");
  return [BACKEND_NAMES[backend] ?? backend, ...version].join(" ");
}
