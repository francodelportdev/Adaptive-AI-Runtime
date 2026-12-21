import { useCallback, useRef, useState } from "react";
import { pickModelFile } from "../../lib/pickModelFile";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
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

  const analyzePath = useCallback(async (path: string) => {
    const id = ++requestId.current;
    setLoading(true);
    setError(null);
    try {
      const analysis = await invokeCommand("analyze_model", { path });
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

  const selectAndAnalyze = useCallback(async () => {
    let path: string | null;
    try {
      path = await pickModelFile();
    } catch (err: unknown) {
      setError(toAnalysisError(err));
      return;
    }
    if (path !== null) await analyzePath(path);
  }, [analyzePath]);

  return { data, loading, error, selectAndAnalyze, analyzePath, clear };
}
