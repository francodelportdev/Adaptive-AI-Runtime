import { useTranslation } from "react-i18next";
import { formatBytes } from "../../../lib/format";
import type { Plan } from "../../recommender/types";
import type { ModelInfo } from "../types";
import { ModelSummary } from "./ModelSummary";

// The open model when it is a file outside the library
export function OpenFileItem({ model, plan }: { model: ModelInfo; plan: Plan | null }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;

  return (
    <div className="rounded-tile border border-accent bg-active px-3 py-2.5">
      <ModelSummary
        name={model.name ?? t("models.unknown")}
        quantization={model.quantization?.name ?? null}
        details={[formatBytes(model.fileSizeBytes, locale), t("models.notInLibrary")]}
        plan={plan}
        note={t("models.planLoading")}
      />
    </div>
  );
}
