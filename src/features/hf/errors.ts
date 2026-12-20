import { getErrorMessage } from "../../lib/tauri";
import { HF_ERROR_KINDS, type HfError } from "./types";

function field<T>(error: object, key: string, check: (value: unknown) => value is T): T | null {
  const value: unknown = (error as Record<string, unknown>)[key];
  return check(value) ? value : null;
}

const isString = (value: unknown): value is string => typeof value === "string";
const isNumber = (value: unknown): value is number => typeof value === "number";

export function toHfError(error: unknown): HfError {
  if (typeof error !== "object" || error === null) {
    return { kind: "unknown", message: getErrorMessage(error), url: null, retryAfterSecs: null };
  }
  const kind = HF_ERROR_KINDS.find((k) => k === field(error, "kind", isString));
  return {
    kind: kind ?? "unknown",
    message: getErrorMessage(error),
    url: field(error, "url", isString),
    retryAfterSecs: field(error, "retryAfterSecs", isNumber),
  };
}
