// A download icon inside a ring that fills with progress; `ratio` is null while unknown
export function ProgressRing({ ratio, size = 20 }: { ratio: number | null; size?: number }) {
  const radius = 8.5;
  const circumference = 2 * Math.PI * radius;
  const filled = ratio === null ? 0 : Math.min(1, Math.max(0, ratio));
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 20 20" className="shrink-0">
      <circle cx="10" cy="10" r={radius} fill="none" strokeWidth="2" className="stroke-track" />
      <circle
        cx="10"
        cy="10"
        r={radius}
        fill="none"
        strokeWidth="2"
        strokeLinecap="round"
        strokeDasharray={`${filled * circumference} ${circumference}`}
        transform="rotate(-90 10 10)"
        className="stroke-accent transition-[stroke-dasharray] duration-300"
      />
      <path
        d="M10 6v6m-2.5-2.5L10 12l2.5-2.5M7 14h6"
        fill="none"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="stroke-text-soft"
      />
    </svg>
  );
}
