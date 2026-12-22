import { invokeCommand, type PickedFile } from "./tauri";

// The dialog opens on the Rust side, which remembers the file for later commands
export function pickModelFile(): Promise<PickedFile | null> {
  return invokeCommand("pick_model_file");
}
