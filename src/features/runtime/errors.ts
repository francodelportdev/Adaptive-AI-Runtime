import { getErrorMessage } from "../../lib/tauri";
import { RUNTIME_ERROR_KINDS, type RuntimeErrorKind } from "./types";

export interface RuntimeErrorInfo {
  kind: RuntimeErrorKind | "unknown";
  message: string | null;
}

export function toRuntimeError(error: unknown): RuntimeErrorInfo {
  if (typeof error === "object" && error !== null && "kind" in error) {
    const { kind } = error;
    const known = RUNTIME_ERROR_KINDS.find((k) => k === kind);
    if (known) return { kind: known, message: getErrorMessage(error) };
  }
  return { kind: "unknown", message: getErrorMessage(error) };
}
