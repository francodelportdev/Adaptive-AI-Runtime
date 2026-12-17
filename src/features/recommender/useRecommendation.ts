import { useCallback, useEffect, useRef, useState } from "react";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import { RECOMMEND_ERROR_KINDS, type Plan, type RecommendErrorKind } from "./types";

const EVALUATE_DEBOUNCE_MS = 200;

type RecommendationError = { kind: RecommendErrorKind | "unknown"; message: string | null };

export interface RecommendationState {
  recommended: Plan | null;
  plan: Plan | null;
  loading: boolean;
  error: RecommendationError | null;
  evaluate: (contextSize: number) => void;
  // Recommends again, e.g. after the active backend changed
  refresh: () => void;
}

function toError(error: unknown): RecommendationError {
  if (typeof error === "object" && error !== null && "kind" in error) {
    const { kind } = error;
    const known = RECOMMEND_ERROR_KINDS.find((k) => k === kind);
    if (known) return { kind: known, message: getErrorMessage(error) };
  }
  return { kind: "unknown", message: getErrorMessage(error) };
}

export function useRecommendation(modelPath: string): RecommendationState {
  const [recommended, setRecommended] = useState<Plan | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<RecommendationError | null>(null);
  const requestId = useRef(0);
  const debounce = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const run = useCallback((request: () => Promise<Plan>, onPlan: (plan: Plan) => void) => {
    const id = ++requestId.current;
    setLoading(true);
    setError(null);
    request()
      .then((result) => {
        if (id === requestId.current) onPlan(result);
      })
      .catch((err: unknown) => {
        if (id === requestId.current) setError(toError(err));
      })
      .finally(() => {
        if (id === requestId.current) setLoading(false);
      });
  }, []);

  const refresh = useCallback(() => {
    clearTimeout(debounce.current);
    run(
      () => invokeCommand("recommend_plan", { modelPath }),
      (result) => {
        setRecommended(result);
        setPlan(result);
      },
    );
  }, [modelPath, run]);

  useEffect(() => {
    refresh();
    return () => {
      requestId.current += 1;
      clearTimeout(debounce.current);
    };
  }, [refresh]);

  const evaluate = useCallback(
    (contextSize: number) => {
      clearTimeout(debounce.current);
      debounce.current = setTimeout(() => {
        run(() => invokeCommand("evaluate_plan", { modelPath, contextSize }), setPlan);
      }, EVALUATE_DEBOUNCE_MS);
    },
    [modelPath, run],
  );

  return { recommended, plan, loading, error, evaluate, refresh };
}
