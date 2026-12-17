import type { ReactNode } from "react";
import type { PageId } from "../pages/types";

const PAGE_ICON_PATHS: Record<PageId, ReactNode> = {
  dashboard: (
    <>
      <rect x="2" y="2" width="5" height="5" rx="1" />
      <rect x="9" y="2" width="5" height="5" rx="1" />
      <rect x="2" y="9" width="5" height="5" rx="1" />
      <rect x="9" y="9" width="5" height="5" rx="1" />
    </>
  ),
  models: (
    <>
      <path d="M8 1.5l5.5 3v7L8 14.5l-5.5-3v-7z" />
      <path d="M2.5 4.5L8 7.5l5.5-3M8 7.5v7" />
    </>
  ),
  hardware: (
    <>
      <rect x="4" y="4" width="8" height="8" rx="1" />
      <path d="M6 1.5v2.5M10 1.5v2.5M6 12v2.5M10 12v2.5M1.5 6h2.5M1.5 10h2.5M12 6h2.5M12 10h2.5" />
    </>
  ),
  chat: <path d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2z" />,
  settings: (
    <>
      <path d="M3 4h1.5M7.5 4H13M3 8h5.5M11.5 8H13M3 12h.5M6.5 12H13" />
      <circle cx="6" cy="4" r="1.5" />
      <circle cx="10" cy="8" r="1.5" />
      <circle cx="5" cy="12" r="1.5" />
    </>
  ),
};

export function PageIcon({ page }: { page: PageId }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      className="size-4 shrink-0"
    >
      {PAGE_ICON_PATHS[page]}
    </svg>
  );
}

export function LogoIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 26 26"
      fill="none"
      stroke="currentColor"
      className="size-[26px] shrink-0 text-accent"
    >
      <rect x="1" y="1" width="24" height="24" rx="7" strokeWidth="1.5" />
      <path d="M7 17V12M11 17V8M15 17V11M19 17V14" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}

export function PlusIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      className="size-3.5 shrink-0"
    >
      <path d="M7 2v10M2 7h10" />
    </svg>
  );
}

export function PlayIcon() {
  return (
    <svg aria-hidden="true" viewBox="0 0 12 12" fill="currentColor" className="size-3 shrink-0">
      <path d="M3 1.5v9l7.5-4.5z" />
    </svg>
  );
}

export function ChevronIcon({ className = "" }: { className?: string }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 12 12"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      className={`size-3 shrink-0 ${className}`}
    >
      <path d="M3 4.5l3 3 3-3" />
    </svg>
  );
}
