import { ChevronDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { LogLine } from "../types";

export function LogsPanel({ logs }: { logs: LogLine[] }) {
  const { t } = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (open && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [logs, open]);

  return (
    <details
      className="group border-t border-border pt-3.5"
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary className="flex list-none items-center justify-between rounded-xs font-medium select-none">
        {t("runtime.logs.title", { count: logs.length })}
        <ChevronDown aria-hidden="true" className="size-3.5 shrink-0 transition-transform group-open:rotate-180" />
      </summary>
      <div
        ref={list}
        tabIndex={0}
        role="region"
        aria-label={t("runtime.logs.title", { count: logs.length })}
        className="mt-2 h-56 overflow-y-auto rounded-control bg-sidebar p-2.5 font-mono text-[10.5px] leading-relaxed text-muted"
      >
        {logs.length === 0 && <p>{t("runtime.logs.empty")}</p>}
        {logs.map((line, index) => (
          <p key={index} className={`break-all whitespace-pre-wrap ${line.stream === "stdout" ? "text-text-soft" : ""}`}>
            {line.text}
          </p>
        ))}
      </div>
    </details>
  );
}
