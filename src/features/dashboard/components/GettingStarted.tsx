import { Check, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import type { NavTarget } from "../../../pages/types";

export const STEPS = ["backend", "model", "speed", "chat"] as const;
export type Step = (typeof STEPS)[number];

const TARGETS: Record<Step, NavTarget> = {
  backend: { page: "settings", section: "backends" },
  model: { page: "models", tab: "discover" },
  speed: { page: "models", tab: "library" },
  chat: { page: "chat" },
};

interface GettingStartedProps {
  done: Record<Step, boolean>;
  onNavigate: (target: NavTarget) => void;
  onHide: () => void;
}

export function GettingStarted({ done, onNavigate, onHide }: GettingStartedProps) {
  const { t } = useTranslation();
  const count = STEPS.filter((step) => done[step]).length;

  return (
    <Card
      title={t("dashboard.start.title")}
      aside={
        <span className="flex items-center gap-3 text-xs text-muted">
          {t("dashboard.start.progress", { done: count, total: STEPS.length })}
          <button type="button" onClick={onHide} className="text-accent hover:underline">
            {t("dashboard.start.hide")}
          </button>
        </span>
      }
    >
      <ol className="grid gap-2 sm:grid-cols-2 xl:grid-cols-4">
        {STEPS.map((step, index) => (
          <li key={step}>
            <button
              type="button"
              onClick={() => onNavigate(TARGETS[step])}
              className="flex h-full w-full items-start gap-3 rounded-tile border border-border p-3 text-left transition-colors hover:bg-active"
            >
              <span
                aria-hidden="true"
                className={`flex size-6 shrink-0 items-center justify-center rounded-full text-xs font-semibold ${
                  done[step] ? "bg-accent text-on-accent" : "bg-track text-muted"
                }`}
              >
                {done[step] ? <Check className="size-3.5" /> : index + 1}
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className={`font-medium ${done[step] ? "text-muted line-through" : ""}`}>
                  {t(`dashboard.start.steps.${step}.title`)}
                  <span className="sr-only">
                    {` · ${t(done[step] ? "dashboard.start.done" : "dashboard.start.todo")}`}
                  </span>
                </span>
                <span className="text-xs text-muted">{t(`dashboard.start.steps.${step}.detail`)}</span>
              </span>
              <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted" />
            </button>
          </li>
        ))}
      </ol>
    </Card>
  );
}
