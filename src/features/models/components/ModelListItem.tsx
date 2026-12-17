import { useTranslation } from "react-i18next";
import { StatusText } from "../../../components/StatusPill";
import { formatBytes, formatParameterCount } from "../../../lib/format";
import { PLAN_STATUS_TONES } from "../../recommender/statusTones";
import type { PlanStatus } from "../../recommender/types";
import type { ModelInfo } from "../types";

export function ModelListItem({ model, status }: { model: ModelInfo; status: PlanStatus | null }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;

  const details = [
    model.parameterCount === null ? null : formatParameterCount(model.parameterCount, locale),
    model.quantization?.name ?? null,
    formatBytes(model.fileSizeBytes, locale),
  ].filter((detail) => detail !== null);

  return (
    <div className="flex flex-col gap-2 rounded-tile border border-accent bg-active p-3.5">
      <p className="text-sm font-semibold break-words">{model.name ?? t("models.unknown")}</p>
      <p className="font-mono text-label text-text-soft">{details.join(" · ")}</p>
      {model.quantization?.source === "tensorTypes" && (
        <p className="text-xs text-muted">{t("models.quantizationInferred")}</p>
      )}
      {status && (
        <StatusText tone={PLAN_STATUS_TONES[status]} label={t(`recommendation.status.${status}`)} />
      )}
    </div>
  );
}
