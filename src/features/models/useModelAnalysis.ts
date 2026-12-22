import { useCallback, useRef, useState } from "react";
import { pickModelFile } from "../../lib/pickModelFile";
import { getErrorMessage, invokeCommand, type PickedFile } from "../../lib/tauri";
import { MODEL_ERROR_KINDS, type ModelAnalysis, type ModelError, type ModelErrorKind } from "./types";

type AnalysisError = { kind: ModelErrorKind | "unknown"; message: string | null };

interface ModelAnalysisState {
  data: ModelAnalysis | null;
  loading: boolean;
  error: AnalysisError | null;
  selectAndAnalyze: () => Promise<void>;
  analyzePath: (path: string) => Promise<void>;
  clear: () => void;
}

function isModelError(error: unknown): error is ModelError {
  if (typeof error !== "object" || error === null || !("kind" in error)) return false;
  const { kind } = error;
  return MODEL_ERROR_KINDS.some((k) => k === kind);
}

function toAnalysisError(error: unknown): AnalysisError {
  if (isModelError(error)) return error;
  return { kind: "unknown", message: getErrorMessage(error) };
}

export function useModelAnalysis(): ModelAnalysisState {
  const [data, setData] = useState<ModelAnalysis | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<AnalysisError | null>(null);
  const requestId = useRef(0);

  const run = useCallback(async (analyze: () => Promise<ModelAnalysis>) => {
    const id = ++requestId.current;
    setLoading(true);
    setError(null);
    try {
      const analysis = await analyze();
      if (id === requestId.current) setData(analysis);
    } catch (err: unknown) {
      if (id === requestId.current) {
        setData(null);
        setError(toAnalysisError(err));
      }
    } finally {
      if (id === requestId.current) setLoading(false);
    }
  }, []);

  const clear = useCallback(() => {
    requestId.current += 1;
    setData(null);
    setError(null);
    setLoading(false);
  }, []);

  // Library models are accepted by path; anything else must come from the dialog
  const analyzePath = useCallback(
    (path: string) => run(() => invokeCommand("analyze_library_model", { modelPath: path })),
    [run],
  );

  const selectAndAnalyze = useCallback(async () => {
    let picked: PickedFile | null;
    try {
      picked = await pickModelFile();
    } catch (err: unknown) {
      setError(toAnalysisError(err));
      return;
    }
    if (picked !== null) await run(() => invokeCommand("analyze_model", { fileId: picked.id }));
  }, [run]);

  return { data, loading, error, selectAndAnalyze, analyzePath, clear };
}
