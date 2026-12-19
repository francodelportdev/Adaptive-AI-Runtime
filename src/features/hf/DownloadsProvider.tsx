import { listen } from "@tauri-apps/api/event";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { invokeCommand } from "../../lib/tauri";
import type { ModelEntry } from "../models/types";
import { toHfError } from "./errors";
import type { DownloadProgress, HfError, PartialDownload } from "./types";

const DOWNLOAD_EVENT = "hf-download";

interface DownloadsContextValue {
  active: DownloadProgress | null;
  partials: PartialDownload[];
  error: HfError | null;
  // Bumped whenever a model lands in the library
  libraryVersion: number;
  lastDownloaded: ModelEntry | null;
  download: (repo: string, quant: string) => Promise<void>;
  resume: (id: string) => Promise<void>;
  cancel: () => void;
  discard: (id: string) => Promise<void>;
  dismissError: () => void;
  dismissDownloaded: () => void;
}

const DownloadsContext = createContext<DownloadsContextValue | null>(null);

// Downloads keep running while the user moves between pages
export function DownloadsProvider({ children }: { children: ReactNode }) {
  const [active, setActive] = useState<DownloadProgress | null>(null);
  const [partials, setPartials] = useState<PartialDownload[]>([]);
  const [error, setError] = useState<HfError | null>(null);
  const [libraryVersion, setLibraryVersion] = useState(0);
  const [lastDownloaded, setLastDownloaded] = useState<ModelEntry | null>(null);

  const refreshPartials = useCallback(async () => {
    try {
      setPartials(await invokeCommand("hf_partial_downloads"));
    } catch (err: unknown) {
      setError(toHfError(err));
    }
  }, []);

  useEffect(() => {
    void invokeCommand("hf_active_download").then(setActive, () => undefined);
    void refreshPartials();
    const unlisten = listen<DownloadProgress>(DOWNLOAD_EVENT, (event) => setActive(event.payload));
    return () => void unlisten.then((stop) => stop());
  }, [refreshPartials]);

  const run = useCallback(
    async (start: () => Promise<ModelEntry>) => {
      setError(null);
      try {
        const entry = await start();
        setLastDownloaded(entry);
        setActive(null);
        setLibraryVersion((v) => v + 1);
      } catch (err: unknown) {
        const failure = toHfError(err);
        // Pausing is not a failure
        if (failure.kind !== "cancelled") setError(failure);
      } finally {
        setActive(null);
        await refreshPartials();
      }
    },
    [refreshPartials],
  );

  const download = useCallback(
    (repo: string, quant: string) => run(() => invokeCommand("hf_download", { repo, quant })),
    [run],
  );
  const resume = useCallback((id: string) => run(() => invokeCommand("hf_resume", { id })), [run]);
  const cancel = useCallback(() => void invokeCommand("hf_cancel_download"), []);
  const discard = useCallback(
    async (id: string) => {
      try {
        await invokeCommand("hf_discard_download", { id });
      } catch (err: unknown) {
        setError(toHfError(err));
      }
      await refreshPartials();
    },
    [refreshPartials],
  );
  const dismissError = useCallback(() => setError(null), []);
  const dismissDownloaded = useCallback(() => setLastDownloaded(null), []);

  const value = useMemo(
    () => ({
      active,
      partials,
      error,
      libraryVersion,
      lastDownloaded,
      download,
      resume,
      cancel,
      discard,
      dismissError,
      dismissDownloaded,
    }),
    [
      active,
      partials,
      error,
      libraryVersion,
      lastDownloaded,
      download,
      resume,
      cancel,
      discard,
      dismissError,
      dismissDownloaded,
    ],
  );
  return <DownloadsContext.Provider value={value}>{children}</DownloadsContext.Provider>;
}

export function useDownloads(): DownloadsContextValue {
  const value = useContext(DownloadsContext);
  if (!value) throw new Error("useDownloads must be used inside DownloadsProvider");
  return value;
}
