import type { Tone } from "../../components/tones";
import type { PlanStatus, UsabilityLevel } from "./types";

export const PLAN_STATUS_TONES: Record<PlanStatus, Tone> = {
  comfortable: "accent",
  tight: "tight",
  runsFromDisk: "tight",
  exceedsRam: "danger",
  doesNotFit: "danger",
};

export const USABILITY_TONES: Record<UsabilityLevel, Tone> = {
  interactive: "accent",
  usable: "info",
  slow: "tight",
  batchOnly: "danger",
};
