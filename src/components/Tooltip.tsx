import type { ReactNode } from "react";

// Shown to the right on hover and keyboard focus. The control inside needs its own accessible name
export function Tooltip({ label, children }: { label: string; children: ReactNode }) {
  return (
    <span className="group/tooltip relative flex">
      {children}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute top-1/2 left-full z-20 ml-2.5 -translate-y-1/2 rounded-control border border-border-strong bg-panel-2 px-2.5 py-1.5 text-xs whitespace-nowrap text-text opacity-0 transition-opacity group-hover/tooltip:opacity-100 group-has-focus-visible/tooltip:opacity-100"
      >
        {label}
      </span>
    </span>
  );
}
