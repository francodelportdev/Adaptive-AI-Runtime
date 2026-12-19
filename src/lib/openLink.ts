import { openUrl } from "@tauri-apps/plugin-opener";

const ALLOWED_HOST = "huggingface.co";

// Opens Hugging Face pages in the browser; any other address is ignored
export async function openHuggingFace(url: string): Promise<void> {
  const parsed = URL.parse(url);
  if (parsed?.protocol !== "https:" || parsed.hostname !== ALLOWED_HOST) return;
  await openUrl(parsed.href);
}
