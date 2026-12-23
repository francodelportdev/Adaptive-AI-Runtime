import { PanelLeftClose, PanelLeftOpen } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { IS_MAC } from "../lib/platform";
import { PAGE_IDS, type PageId } from "../pages/types";
import { LogoIcon, PageIcon } from "./icons";
import { Tooltip } from "./Tooltip";

interface SidebarProps {
  activePage: PageId;
  onNavigate: (page: PageId) => void;
  collapsed: boolean;
  onToggle: () => void;
  // Shown above the footer on every page
  downloads: ReactNode;
  footer: ReactNode;
}

export function Sidebar({ activePage, onNavigate, collapsed, onToggle, downloads, footer }: SidebarProps) {
  const { t } = useTranslation();
  const toggleLabel = t(collapsed ? "nav.expand" : "nav.collapse", { shortcut: IS_MAC ? "⌘B" : "Ctrl+B" });
  const ToggleIcon = collapsed ? PanelLeftOpen : PanelLeftClose;
  const toggle = (
    <button
      type="button"
      aria-label={toggleLabel}
      aria-expanded={!collapsed}
      title={collapsed ? undefined : toggleLabel}
      onClick={onToggle}
      className="flex items-center rounded-control p-2.5 text-muted transition-colors hover:bg-active/60 hover:text-text"
    >
      <ToggleIcon aria-hidden="true" className="size-4 shrink-0" />
    </button>
  );

  return (
    // Tooltips stick out of the collapsed sidebar, so only the wide one can scroll
    <aside
      className={`flex shrink-0 flex-col border-r border-border bg-sidebar py-3 ${
        collapsed ? "w-15 px-3" : "w-58 overflow-y-auto px-3.5"
      }`}
    >
      <div className={`flex items-center pb-2 ${collapsed ? "" : "justify-between pl-2.5"}`}>
        {!collapsed && <LogoIcon size={24} />}
        {collapsed ? <Tooltip label={toggleLabel}>{toggle}</Tooltip> : toggle}
      </div>
      <nav aria-label={t("nav.label")} className="flex flex-col gap-1">
        {PAGE_IDS.map((page) => {
          const isActive = page === activePage;
          const label = t(`nav.${page}`);
          const button = (
            <button
              key={page}
              type="button"
              onClick={() => onNavigate(page)}
              aria-current={isActive ? "page" : undefined}
              aria-label={collapsed ? label : undefined}
              className={`flex items-center gap-2.5 rounded-control p-2.5 text-left transition-colors ${
                isActive
                  ? "bg-active text-text shadow-[inset_2px_0_0_var(--color-accent)]"
                  : "text-muted hover:bg-active/60 hover:text-text"
              }`}
            >
              <PageIcon page={page} />
              {!collapsed && label}
            </button>
          );
          return collapsed ? (
            <Tooltip key={page} label={label}>
              {button}
            </Tooltip>
          ) : (
            button
          );
        })}
      </nav>
      <div className="mt-auto flex flex-col gap-2.5 pt-4">
        {downloads}
        {footer}
      </div>
    </aside>
  );
}
