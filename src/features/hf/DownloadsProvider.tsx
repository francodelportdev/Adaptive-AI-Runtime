import type { TFunction } from "i18next";
import { listen } from "@tauri-apps/api/event";
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { formatBytes } from "../../lib/format";
import { invokeCommand } from "../../lib/tauri";
import type { ModelEntry } from "../models/types";
import { useNotifications } from "../notifications/NotificationsProvider";
import { downloadName } from "./downloadName";
import { toHfError } from "./errors";
import type { DownloadProgress, HfError, PartialDownload } from "./types";

const DOWNLOAD_EVENT = "hf-download";

// A download that stopped on an error, with what was saved of it
export interface DownloadFailure {
  id: string;
  repo: string;
  quant: string;
  error: HfError;
  receivedBytes: number;
  totalBytes: number;
}

interface DownloadsContextValue {
  active: DownloadProgress | null;
  partials: PartialDownload[];
  failure: DownloadFailure | null;
  // Bumped whenever a model lands in the library
  libraryVersion: number;
  download: (repo: string, quant: string) => Promise<void>;
  resume: (id: string) => Promise<void>;
  // Stops the running download and keeps its parts
  pause: () => void;
  // Stops it if it runs, and deletes its parts
  discard: (id: string) => Promise<void>;
  retry: (failure: DownloadFailure) => Promise<void>;
  dismissFailure: () => void;
}

const DownloadsContext = createContext<DownloadsContextValue | null>(null);

interface DownloadsProviderProps {
  onOpenModel: (id: string) => void;
  children: ReactNode;
}

// Downloads keep running while the user moves between pages
export function DownloadsProvider({ onOpenModel, children }: DownloadsProviderProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { notify, dismissTag } = useNotifications();
  const [active, setActive] = useState<DownloadProgress | null>(null);
  const [partials, setPartials] = useState<PartialDownload[]>([]);
  const [failure, setFailure] = useState<DownloadFailure | null>(null);
  const [libraryVersion, setLibraryVersion] = useState(0);
  // The last progress seen, so a failure can say how much was saved
  const lastProgress = useRef<DownloadProgress | null>(null);
  // Kept in a ref so the notice's action always reaches the current page
  const openModel = useRef(onOpenModel);
  openModel.current = onOpenModel;

  const refreshPartials = useCallback(async () => {
    try {
      const list = await invokeCommand("hf_partial_downloads");
      setPartials(list);
      return list;
    } catch {
      return [];
    }
  }, []);

  useEffect(() => {
    void invokeCommand("hf_active_download").then(setActive, () => undefined);
    void refreshPartials();
    const unlisten = listen<DownloadProgress>(DOWNLOAD_EVENT, (event) => {
      lastProgress.current = event.payload;
      setActive(event.payload);
    });
    return () => void unlisten.then((stop) => stop());
  }, [refreshPartials]);

  const startRef = useRef<(request: { repo: string; quant: string; id: string | null }) => Promise<void>>(
    async () => undefined,
  );

  const start = useCallback(
    async ({ repo, quant, id }: { repo: string; quant: string; id: string | null }) => {
      setFailure(null);
      lastProgress.current = null;
      // A failure reported for this model no longer holds once it is running again
      const tag = `download:${repo}:${quant}`;
      dismissTag(tag);
      try {
        const entry: ModelEntry = id
          ? await invokeCommand("hf_resume", { id })
          : await invokeCommand("hf_download", { repo, quant });
        setLibraryVersion((v) => v + 1);
        notify({
          tone: "success",
          title: t("downloads.notify.doneTitle"),
          body: t("downloads.notify.doneBody", { name: downloadName(repo, quant) }),
          action: { label: t("downloads.notify.openModel"), run: () => openModel.current(entry.id) },
          tag,
        });
      } catch (err: unknown) {
        const error = toHfError(err);
        // Pausing and cancelling are not failures
        if (error.kind === "cancelled") return;
        const saved = (await refreshPartials()).find((p) => p.repo === repo && p.quant === quant);
        const progress = lastSeen(lastProgress);
        const failed: DownloadFailure = {
          id: saved?.id ?? progress?.id ?? id ?? "",
          repo,
          quant,
          error,
          receivedBytes: saved?.receivedBytes ?? 0,
          totalBytes: saved?.totalBytes ?? progress?.totalBytes ?? 0,
        };
        setFailure(failed);
        notify({
          tone: "error",
          title: t("downloads.notify.failedTitle", { name: downloadName(repo, quant) }),
          body: failureMessage(t, failed, locale),
          action: { label: t("downloads.retry"), run: () => void startRef.current(retryRequest(failed, saved)) },
          tag,
        });
      } finally {
        setActive(null);
        await refreshPartials();
      }
    },
    [dismissTag, locale, notify, refreshPartials, t],
  );
  startRef.current = start;

  const download = useCallback((repo: string, quant: string) => start({ repo, quant, id: null }), [start]);
  const resume = useCallback(
    async (id: string) => {
      const partial = partials.find((p) => p.id === id);
      await start({ repo: partial?.repo ?? "", quant: partial?.quant ?? "", id });
    },
    [partials, start],
  );
  const retry = useCallback(
    (failed: DownloadFailure) => start(retryRequest(failed, partials.find((p) => p.id === failed.id))),
    [partials, start],
  );
  const pause = useCallback(() => void invokeCommand("hf_cancel_download"), []);
  const discard = useCallback(
    async (id: string) => {
      try {
        await invokeCommand("hf_discard_download", { id });
        setFailure((current) => (current?.id === id ? null : current));
      } catch (err: unknown) {
        const partial = partials.find((p) => p.id === id);
        if (partial) {
          setFailure({ ...partial, error: toHfError(err) });
        }
      }
      await refreshPartials();
    },
    [partials, refreshPartials],
  );
  const dismissFailure = useCallback(() => setFailure(null), []);

  const value = useMemo(
    () => ({ active, partials, failure, libraryVersion, download, resume, pause, discard, retry, dismissFailure }),
    [active, partials, failure, libraryVersion, download, resume, pause, discard, retry, dismissFailure],
  );
  return <DownloadsContext.Provider value={value}>{children}</DownloadsContext.Provider>;
}

// Read through a function, since the compiler cannot see the listener update the ref mid-await
function lastSeen(ref: { current: DownloadProgress | null }): DownloadProgress | null {
  return ref.current;
}

// Continues from the saved parts when there are any, otherwise starts again
function retryRequest(failed: DownloadFailure, saved: PartialDownload | undefined) {
  return { repo: failed.repo, quant: failed.quant, id: saved ? saved.id : null };
}


// A dropped connection is the common case, so it says what was kept rather than what broke
export function failureMessage(t: TFunction, failure: DownloadFailure, locale: string): string {
  if (failure.error.kind === "network" && failure.receivedBytes > 0) {
    return t("downloads.interrupted", { saved: savedAmount(t, failure.receivedBytes, failure.totalBytes, locale) });
  }
  return t(`hf.errors.${failure.error.kind}`, { seconds: failure.error.retryAfterSecs ?? "?" });
}

// "1.3 of 2.3 GB" reads better than two units in one sentence, once both fit in gigabytes
export function savedAmount(t: TFunction, received: number, total: number, locale: string): string {
  if (total < GIB) {
    return t("hf.progress.bytes", { received: formatBytes(received, locale), total: formatBytes(total, locale) });
  }
  const gb = (bytes: number) => new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(bytes / GIB);
  return t("downloads.savedGb", { received: gb(received), total: gb(total) });
}

const GIB = 1024 ** 3;

export function useDownloads(): DownloadsContextValue {
  const value = useContext(DownloadsContext);
  if (!value) throw new Error("useDownloads must be used inside DownloadsProvider");
  return value;
}
