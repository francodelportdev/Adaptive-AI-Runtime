import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { PAGE_IDS, type PageId } from "../pages/types";
import { LogoIcon, PageIcon } from "./icons";

interface SidebarProps {
  activePage: PageId;
  onNavigate: (page: PageId) => void;
  footer: ReactNode;
}

export function Sidebar({ activePage, onNavigate, footer }: SidebarProps) {
  const { t } = useTranslation();

  return (
    <aside className="flex w-58 shrink-0 flex-col overflow-y-auto border-r border-border bg-sidebar px-3.5 py-5">
      <div className="flex items-center gap-2.5 px-2 pb-5.5">
        <LogoIcon />
        <div className="flex flex-col leading-tight">
          <span className="font-heading text-sm font-semibold tracking-tight">{t("app.brand")}</span>
          <span className="text-label text-muted">{t("app.product")}</span>
        </div>
      </div>
      <nav aria-label={t("nav.label")} className="flex flex-col gap-1">
        {PAGE_IDS.map((page) => {
          const isActive = page === activePage;
          return (
            <button
              key={page}
              type="button"
              onClick={() => onNavigate(page)}
              aria-current={isActive ? "page" : undefined}
              className={`flex items-center gap-2.5 rounded-control px-2.5 py-2 text-left transition-colors ${
                isActive
                  ? "bg-active text-text shadow-[inset_2px_0_0_var(--color-accent)]"
                  : "text-muted hover:bg-active/60 hover:text-text"
              }`}
            >
              <PageIcon page={page} />
              {t(`nav.${page}`)}
            </button>
          );
        })}
      </nav>
      <div className="mt-auto pt-4">{footer}</div>
    </aside>
  );
}
