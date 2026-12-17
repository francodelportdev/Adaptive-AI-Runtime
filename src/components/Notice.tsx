import type { ReactNode } from "react";

interface NoticeProps {
  title: string;
  action?: ReactNode;
  children: ReactNode;
}

// Something worth the user's attention that is not an error
export function Notice({ title, action, children }: NoticeProps) {
  return (
    <section
      aria-label={title}
      className="flex items-center justify-between gap-4 rounded-tile border border-tight/30 bg-tight/10 px-4 py-3"
    >
      <div className="flex min-w-0 flex-col gap-1 text-text-soft">
        <p className="font-medium text-tight">{title}</p>
        {children}
      </div>
      {action}
    </section>
  );
}
