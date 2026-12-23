import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { useBackends } from "../features/backends/BackendsProvider";
import { NoBackendNotice } from "../features/backends/components/NoBackendNotice";
import { hasChatted } from "../features/chat/firstChat";
import { GettingStarted, STEPS, type Step } from "../features/dashboard/components/GettingStarted";
import { MachineCard } from "../features/dashboard/components/MachineCard";
import { RecommendedModels } from "../features/dashboard/components/RecommendedModels";
import { StatusCard } from "../features/dashboard/components/StatusCard";
import { useMachineSummary } from "../features/dashboard/useMachineSummary";
import { useLibrary } from "../features/models/useLibrary";
import type { NavTarget } from "./types";

const STORAGE_KEY = "gettingStarted";
type Visibility = "shown" | "hidden" | null;

function storedVisibility(): Visibility {
  const value = localStorage.getItem(STORAGE_KEY);
  return value === "shown" || value === "hidden" ? value : null;
}

export function DashboardPage({ onNavigate }: { onNavigate: (target: NavTarget) => void }) {
  const { t } = useTranslation();
  const { registry } = useBackends();
  const { models } = useLibrary();
  const { summary, error } = useMachineSummary();
  const [visibility, setVisibility] = useState<Visibility>(storedVisibility);

  const done: Record<Step, boolean> = {
    backend: registry.installed.length > 0,
    model: models.length > 0,
    speed: summary?.speedMeasured ?? false,
    chat: hasChatted(),
  };
  const allDone = STEPS.every((step) => done[step]);
  // Hidden by itself once every step is done, unless reopened
  const showChecklist = visibility === "shown" || (visibility === null && !allDone);
  const setChecklist = (next: Exclude<Visibility, null>) => {
    localStorage.setItem(STORAGE_KEY, next);
    setVisibility(next);
  };

  return (
    <>
      <PageHeader title={t("nav.dashboard")}>
        {!showChecklist && (
          <button type="button" onClick={() => setChecklist("shown")} className="text-xs text-accent hover:underline">
            {t("dashboard.start.show")}
          </button>
        )}
      </PageHeader>
      <PageBody>
        <NoBackendNotice onOpenSettings={() => onNavigate({ page: "settings", section: "backends" })} />
        {showChecklist && <GettingStarted done={done} onNavigate={onNavigate} onHide={() => setChecklist("hidden")} />}
        <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_20rem]">
          <div className="flex min-w-0 flex-col gap-4">
            <MachineCard summary={summary} error={error} onNavigate={onNavigate} />
            <RecommendedModels library={models} onNavigate={onNavigate} />
          </div>
          <StatusCard freeBytes={summary?.modelsDiskFreeBytes ?? null} onNavigate={onNavigate} />
        </div>
      </PageBody>
    </>
  );
}
