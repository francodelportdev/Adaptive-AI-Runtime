import { useCallback, useEffect, useState } from "react";
import { invokeCommand } from "../../lib/tauri";
import { useDownloads } from "../hf/DownloadsProvider";
import type { ModelEntry } from "./types";

// The models folder and registered files; refreshed after each download
export function useLibrary(): { models: ModelEntry[]; refresh: () => void } {
  const { libraryVersion } = useDownloads();
  const [models, setModels] = useState<ModelEntry[]>([]);

  const refresh = useCallback(() => {
    invokeCommand("list_models").then(setModels, () => setModels([]));
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh, libraryVersion]);

  return { models, refresh };
}
