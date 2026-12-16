import type { Tone } from "../../components/tones";
import type { PlanStatus } from "./types";

export const PLAN_STATUS_TONES: Record<PlanStatus, Tone> = {
  comfortable: "accent",
  tight: "tight",
  exceedsRam: "danger",
  doesNotFit: "danger",
};
