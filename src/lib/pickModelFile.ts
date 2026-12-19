import { open } from "@tauri-apps/plugin-dialog";

export function pickModelFile(): Promise<string | null> {
  return open({
    multiple: false,
    directory: false,
    filters: [{ name: "GGUF", extensions: ["gguf"] }],
  });
}
