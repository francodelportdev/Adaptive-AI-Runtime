import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../components/Alert";
import { PlusIcon } from "../components/icons";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { SectionLabel } from "../components/SectionLabel";
import { ModelListItem } from "../features/models/components/ModelListItem";
import type { ModelInfo } from "../features/models/types";
import { useModelAnalysis } from "../features/models/useModelAnalysis";
import { PlanPanel } from "../features/recommender/components/PlanPanel";
import { useRecommendation } from "../features/recommender/useRecommendation";

export function ModelsPage({ onOpenChat }: { onOpenChat: () => void }) {
  const { t } = useTranslation();
  const { data, loading, error, selectAndAnalyze } = useModelAnalysis();

  const openButton = (
    <button
      type="button"
      onClick={() => void selectAndAnalyze()}
      disabled={loading}
      className="flex items-center justify-center gap-2 rounded-tile border border-dashed border-border-strong p-3 text-text-soft transition-colors hover:bg-panel hover:text-text disabled:cursor-not-allowed disabled:opacity-50"
    >
      <PlusIcon />
      {t(data ? "models.openAnother" : "models.open")}
    </button>
  );

  return (
    <>
      <PageHeader title={t("nav.models")} />
      <PageBody>
        {error && <Alert message={t(`models.errors.${error.kind}`)} detail={error.message} />}
        {data && !loading ? (
          <ModelWorkspace
            key={data.info.filePath}
            model={data.info}
            openButton={openButton}
            onOpenChat={onOpenChat}
          />
        ) : (
          <div className="flex flex-1 gap-6">
            <ModelColumn>{openButton}</ModelColumn>
            <div className="flex flex-1 items-center justify-center rounded-card border border-border bg-panel p-6 text-muted">
              <p role="status">{t(loading ? "models.analyzing" : "models.empty")}</p>
            </div>
          </div>
        )}
      </PageBody>
    </>
  );
}

interface ModelWorkspaceProps {
  model: ModelInfo;
  openButton: ReactNode;
  onOpenChat: () => void;
}

function ModelWorkspace({ model, openButton, onOpenChat }: ModelWorkspaceProps) {
  const recommendation = useRecommendation(model.filePath);

  return (
    <div className="flex flex-1 gap-6">
      <ModelColumn>
        <ModelListItem model={model} status={recommendation.recommended?.status ?? null} />
        {openButton}
      </ModelColumn>
      <PlanPanel model={model} recommendation={recommendation} onRunStarted={onOpenChat} />
    </div>
  );
}

function ModelColumn({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <section aria-label={t("models.current")} className="flex w-56 shrink-0 flex-col gap-2.5 xl:w-66">
      <SectionLabel>{t("models.current")}</SectionLabel>
      {children}
    </section>
  );
}
