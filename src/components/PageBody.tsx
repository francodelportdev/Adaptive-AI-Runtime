import type { ReactNode } from "react";

export function PageBody({ children }: { children: ReactNode }) {
  return <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-7 py-6">{children}</div>;
}
