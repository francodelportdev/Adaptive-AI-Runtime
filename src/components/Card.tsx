import { type ReactNode, useId } from "react";
import { SectionLabel } from "./SectionLabel";

interface CardProps {
  title: string;
  aside?: ReactNode;
  children: ReactNode;
}

export function Card({ title, aside, children }: CardProps) {
  const titleId = useId();

  return (
    <section
      aria-labelledby={titleId}
      className="flex min-w-0 flex-col gap-3.5 rounded-card border border-border bg-panel px-6 py-5"
    >
      <div className="flex items-center justify-between gap-4">
        <SectionLabel id={titleId}>{title}</SectionLabel>
        {aside}
      </div>
      {children}
    </section>
  );
}
