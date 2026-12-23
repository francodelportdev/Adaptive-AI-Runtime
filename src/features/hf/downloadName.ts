// "Qwen/Qwen3-4B-GGUF" and "Q4_K_M" become "Qwen3-4B Q4_K_M": short enough for the sidebar
export function downloadName(repo: string, quant: string): string {
  const model = (repo.split("/").pop() ?? repo).replace(/[-_.]?GGUF$/i, "");
  return quant ? `${model} ${quant}` : model;
}
