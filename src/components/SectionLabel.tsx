import type { ReactNode } from "react";

export function SectionLabel({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <h2 id={id} className="text-label font-semibold tracking-[0.08em] text-muted uppercase">
      {children}
    </h2>
  );
}
