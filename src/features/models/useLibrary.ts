import { useCallback, useEffect, useRef, useState } from "react";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import { useBenchmark } from "../benchmark/BenchmarkProvider";
import { useDownloads } from "../hf/DownloadsProvider";
import { LIBRARY_ERROR_KINDS, type LibraryErrorInfo, type ModelEntry, type ModelOverview } from "./types";

export interface Library {
  models: ModelEntry[];
  // By model id; null until every header was read once
  overviews: Map<string, ModelOverview> | null;
  remove: (id: string) => Promise<LibraryErrorInfo | null>;
}

function toLibraryError(error: unknown): LibraryErrorInfo {
  const kind =
    typeof error === "object" && error !== null && "kind" in error
      ? LIBRARY_ERROR_KINDS.find((k) => k === error.kind)
      : undefined;
  return { kind: kind ?? "unknown", message: getErrorMessage(error) };
}

// The models folder and registered files; refreshed after each download, measurement and removal
export function useLibrary(): Library {
  const { libraryVersion } = useDownloads();
  const { measurements } = useBenchmark();
  const [models, setModels] = useState<ModelEntry[]>([]);
  const [overviews, setOverviews] = useState<Library["overviews"]>(null);
  const request = useRef(0);

  const refresh = useCallback(() => {
    const id = ++request.current;
    const show = (action: () => void) => id === request.current && action();
    invokeCommand("list_models").then(
      (list) => show(() => setModels(list)),
      () => show(() => setModels([])),
    );
    invokeCommand("get_model_overviews").then(
      (list) => show(() => setOverviews(new Map(list.map((o) => [o.id, o])))),
      () => show(() => setOverviews(new Map())),
    );
  }, []);

  useEffect(refresh, [refresh, libraryVersion, measurements]);

  const remove = useCallback(
    async (id: string) => {
      try {
        await invokeCommand("remove_model", { id });
        return null;
      } catch (err: unknown) {
        return toLibraryError(err);
      } finally {
        refresh();
      }
    },
    [refresh],
  );

  return { models, overviews, remove };
}
