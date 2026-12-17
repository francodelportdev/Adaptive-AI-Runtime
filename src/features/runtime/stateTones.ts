import type { Tone } from "../../components/tones";
import type { RuntimeState } from "./types";

export const RUNTIME_STATE_TONES: Record<RuntimeState, Tone> = {
  stopped: "neutral",
  starting: "info",
  loading: "info",
  ready: "accent",
  error: "danger",
};
