import { listen } from "@tauri-apps/api/event";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import {
  BENCHMARK_ERROR_KINDS,
  type BackendComparison,
  type BenchmarkErrorInfo,
  type BenchmarkProgress,
  type SavedComparison,
} from "./types";

const PROGRESS_EVENT = "benchmark-progress";

export type BenchmarkTask = "threads" | "backends" | "disk";

interface BenchmarkContextValue {
  running: BenchmarkTask | null;
  progress: BenchmarkProgress | null;
  // Failure of the last benchmark, kept with the task it belongs to
  failure: { task: BenchmarkTask; error: BenchmarkErrorInfo } | null;
  comparison: BackendComparison | null;
  // Saved results, newest first
  comparisons: SavedComparison[];
  // Grows with every saved measurement, so open plans know when to refresh
  measurements: number;
  measureThreads: (modelPath: string) => Promise<void>;
  // Measures the disk that holds the file
  measureDisk: (filePath: string) => Promise<void>;
  compareBackend: (id: string, modelPath: string) => Promise<void>;
  cancel: () => void;
}

const BenchmarkContext = createContext<BenchmarkContextValue | null>(null);

function toBenchmarkError(error: unknown): BenchmarkErrorInfo {
  const kind =
    typeof error === "object" && error !== null && "kind" in error
      ? BENCHMARK_ERROR_KINDS.find((k) => k === error.kind)
      : undefined;
  return { kind: kind ?? "unknown", message: getErrorMessage(error) };
}

// Lives above the pages so a benchmark keeps reporting while the user navigates
export function BenchmarkProvider({ children }: { children: ReactNode }) {
  const [running, setRunning] = useState<BenchmarkTask | null>(null);
  const [progress, setProgress] = useState<BenchmarkProgress | null>(null);
  const [failure, setFailure] = useState<BenchmarkContextValue["failure"]>(null);
  const [comparison, setComparison] = useState<BackendComparison | null>(null);

  const [comparisons, setComparisons] = useState<SavedComparison[]>([]);
  const [measurements, setMeasurements] = useState(0);

  // Without them the variants just show no measurement
  const loadComparisons = useCallback(
    () => invokeCommand("get_backend_comparisons").then(setComparisons, () => undefined),
    [],
  );

  useEffect(() => {
    void loadComparisons();
    const unlisten = listen<BenchmarkProgress>(PROGRESS_EVENT, (event) => setProgress(event.payload));
    return () => void unlisten.then((stop) => stop());
  }, [loadComparisons]);

  const run = useCallback(async <T,>(task: BenchmarkTask, request: () => Promise<T>): Promise<T | null> => {
    setRunning(task);
    setProgress(null);
    setFailure(null);
    try {
      return await request();
    } catch (err: unknown) {
      setFailure({ task, error: toBenchmarkError(err) });
      return null;
    } finally {
      setRunning(null);
    }
  }, []);

  const measureThreads = useCallback(
    async (modelPath: string) => {
      const measured = await run("threads", () => invokeCommand("benchmark_threads", { modelPath }));
      if (measured) setMeasurements((count) => count + 1);
    },
    [run],
  );
  const measureDisk = useCallback(
    async (filePath: string) => {
      const measured = await run("disk", () => invokeCommand("benchmark_disk", { filePath }));
      if (measured) setMeasurements((count) => count + 1);
    },
    [run],
  );
  const compareBackend = useCallback(
    async (id: string, modelPath: string) => {
      setComparison(null);
      setComparison(await run("backends", () => invokeCommand("compare_backend", { id, modelPath })));
      await loadComparisons();
    },
    [run, loadComparisons],
  );
  const cancel = useCallback(() => void invokeCommand("cancel_benchmark"), []);

  const value = useMemo(
    () => ({
      running,
      progress,
      failure,
      comparison,
      comparisons,
      measurements,
      measureThreads,
      measureDisk,
      compareBackend,
      cancel,
    }),
    [
      running,
      progress,
      failure,
      comparison,
      comparisons,
      measurements,
      measureThreads,
      measureDisk,
      compareBackend,
      cancel,
    ],
  );
  return <BenchmarkContext.Provider value={value}>{children}</BenchmarkContext.Provider>;
}

export function useBenchmark(): BenchmarkContextValue {
  const context = useContext(BenchmarkContext);
  if (!context) throw new Error("useBenchmark must be used inside BenchmarkProvider");
  return context;
}
