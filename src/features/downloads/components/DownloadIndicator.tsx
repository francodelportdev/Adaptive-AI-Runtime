import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Tooltip } from "../../../components/Tooltip";
import { formatPercent } from "../../../lib/format";
import { useBackends } from "../../backends/BackendsProvider";
import { variantLabel } from "../../backends/variantLabel";
import { downloadName } from "../../hf/downloadName";
import { useDownloads } from "../../hf/DownloadsProvider";
import { progressDetail } from "../progressText";
import { DownloadList } from "./DownloadList";
import { ProgressRing } from "./ProgressRing";

interface Summary {
  name: string;
  detail: string;
  ratio: number | null;
}

// What the sidebar shows: the running download, else the backend install, else what waits
function useSummary(): Summary | null {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { active, partials, failure } = useDownloads();
  const { installing, progress } = useBackends();

  if (active) {
    return {
      name: downloadName(active.repo, active.quant),
      detail: progressDetail(t, active, locale),
      ratio: active.totalBytes > 0 ? active.receivedBytes / active.totalBytes : null,
    };
  }
  if (installing) {
    const ratio = progress && progress.totalBytes > 0 ? progress.receivedBytes / progress.totalBytes : null;
    return {
      name: t("downloads.backendName", { variant: variantLabel(installing) }),
      detail:
        progress?.phase === "downloading"
          ? formatPercent(progress.receivedBytes, progress.totalBytes, locale)
          : t(`downloads.backendPhase.${progress?.phase ?? "preparing"}`),
      ratio,
    };
  }
  if (failure) {
    return { name: downloadName(failure.repo, failure.quant), detail: t("downloads.failed"), ratio: null };
  }
  if (partials.length > 0) {
    return { name: t("downloads.title"), detail: t("downloads.pausedCount", { count: partials.length }), ratio: null };
  }
  return null;
}

// Visible on every page while something downloads, is paused or failed
export function DownloadIndicator({ collapsed }: { collapsed: boolean }) {
  const { t } = useTranslation();
  const summary = useSummary();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState<{ left: number; bottom: number } | null>(null);
  const panelId = useId();

  useEffect(() => {
    if (!open) return;
    const close = (event: Event) => {
      // Escape inside the cancel dialog closes only the dialog
      if (document.querySelector("dialog[open]")) return;
      if (event instanceof KeyboardEvent) {
        if (event.key !== "Escape") return;
        setOpen(false);
        button.current?.focus();
        return;
      }
      const target = event.target;
      if (target instanceof Node && !panel.current?.contains(target) && !button.current?.contains(target)) {
        setOpen(false);
      }
    };
    document.addEventListener("keydown", close);
    document.addEventListener("pointerdown", close);
    return () => {
      document.removeEventListener("keydown", close);
      document.removeEventListener("pointerdown", close);
    };
  }, [open]);

  if (!summary) return null;

  const toggle = () => {
    const rect = button.current?.getBoundingClientRect();
    if (rect) setAnchor({ left: rect.right + 10, bottom: window.innerHeight - rect.bottom });
    setOpen((value) => !value);
  };
  const label = t("downloads.indicator", { name: summary.name, detail: summary.detail });
  const trigger = (
    <button
      ref={button}
      type="button"
      onClick={toggle}
      aria-expanded={open}
      aria-controls={panelId}
      aria-label={collapsed ? label : undefined}
      className={`flex w-full items-center gap-2.5 rounded-control text-left transition-colors hover:bg-active/60 ${
        collapsed ? "justify-center p-2.5" : "border border-border bg-panel px-3 py-2.5"
      } ${open ? "bg-active/60" : ""}`}
    >
      <ProgressRing ratio={summary.ratio} />
      {!collapsed && (
        <span className="flex min-w-0 flex-col">
          <span className="truncate text-sm font-medium text-text">{summary.name}</span>
          <span className="tabular-nums text-xs text-muted">{summary.detail}</span>
        </span>
      )}
    </button>
  );

  return (
    <>
      {collapsed ? <Tooltip label={label}>{trigger}</Tooltip> : trigger}
      {open && anchor && (
        <div
          ref={panel}
          id={panelId}
          role="dialog"
          aria-label={t("downloads.title")}
          style={{ left: anchor.left, bottom: anchor.bottom }}
          className="fixed z-30 flex max-h-[70vh] w-110 max-w-[calc(100vw-6rem)] flex-col gap-3 overflow-y-auto rounded-card border border-border-strong bg-panel px-4 py-4 shadow-lg"
        >
          <h2 className="font-heading text-base font-semibold">{t("downloads.title")}</h2>
          <DownloadList />
        </div>
      )}
    </>
  );
}
