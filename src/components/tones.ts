export type Tone = "neutral" | "accent" | "info" | "tight" | "danger";

export const TONE_TEXT: Record<Tone, string> = {
  neutral: "text-muted",
  accent: "text-accent",
  info: "text-weights",
  tight: "text-tight",
  danger: "text-danger",
};

export const TONE_FILL: Record<Tone, string> = {
  neutral: "bg-panel-2 text-text",
  accent: "bg-accent/12 text-accent",
  info: "bg-weights/12 text-weights",
  tight: "bg-tight/14 text-tight",
  danger: "bg-danger/12 text-danger",
};
