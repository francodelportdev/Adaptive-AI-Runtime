import type { ReactNode } from "react";

// Without `scroll` the page fills the window and its parts scroll on their own
export function PageBody({ children, scroll = true }: { children: ReactNode; scroll?: boolean }) {
  return (
    <div
      className={`flex min-h-0 flex-1 flex-col gap-4 px-7 py-6 ${scroll ? "overflow-y-auto" : "overflow-hidden"}`}
    >
      {children}
    </div>
  );
}
