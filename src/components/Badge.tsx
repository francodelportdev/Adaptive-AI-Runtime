import { TONE_FILL, type Tone } from "./tones";

export function Badge({ label, tone = "neutral" }: { label: string; tone?: Tone }) {
  return (
    <span className={`rounded-md px-2 py-1 font-mono text-label ${TONE_FILL[tone]}`}>{label}</span>
  );
}
