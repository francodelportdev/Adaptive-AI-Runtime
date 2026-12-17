import { TONE_FILL, TONE_TEXT, type Tone } from "./tones";

interface StatusProps {
  tone: Tone;
  label: string;
}

function Dot({ className }: { className: string }) {
  return <span aria-hidden="true" className={`shrink-0 rounded-full bg-current ${className}`} />;
}

export function StatusPill({ tone, label }: StatusProps) {
  return (
    <span
      className={`inline-flex shrink-0 items-center gap-2 rounded-full px-3 py-1.5 text-ui font-semibold ${TONE_FILL[tone]}`}
    >
      <Dot className="size-2" />
      {label}
    </span>
  );
}

// Same meaning as StatusPill without the filled background
export function StatusText({ tone, label }: StatusProps) {
  return (
    <span className={`inline-flex items-center gap-1.5 text-xs ${TONE_TEXT[tone]}`}>
      <Dot className="size-[7px]" />
      {label}
    </span>
  );
}
