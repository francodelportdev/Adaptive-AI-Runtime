import type { ReactNode } from "react";

interface PageHeaderProps {
  title: string;
  // Short technical details next to the title
  meta?: string;
  children?: ReactNode;
}

export function PageHeader({ title, meta, children }: PageHeaderProps) {
  return (
    <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-border px-7">
      <div className="flex min-w-0 items-baseline gap-3">
        <h1 className="truncate font-heading text-lg font-semibold" title={title}>
          {title}
        </h1>
        {meta && <span className="shrink-0 tabular-nums text-label text-muted">{meta}</span>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-3">{children}</div>}
    </header>
  );
}
