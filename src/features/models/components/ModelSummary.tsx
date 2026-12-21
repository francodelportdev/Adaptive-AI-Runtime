import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { StatusText } from "../../../components/StatusPill";
import { formatSpeed } from "../../../lib/format";
import { PLAN_STATUS_TONES, USABILITY_TONES } from "../../recommender/statusTones";
import type { Plan } from "../../recommender/types";

interface ModelSummaryProps {
  name: string;
  quantization: string | null;
  details: string[];
  plan: Plan | null;
  // Shown instead of the plan
  note: string;
}

export function ModelSummary({ name, quantization, details, plan, note }: ModelSummaryProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;

  return (
    <span className="flex flex-col gap-1.5">
      <span className="line-clamp-2 text-sm leading-5 font-semibold wrap-anywhere" title={name}>
        {name}
      </span>
      <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
        {quantization && <Badge label={quantization} />}
        {details.join(" · ")}
      </span>
      {plan ? (
        <>
          <StatusText tone={PLAN_STATUS_TONES[plan.status]} label={t(`recommendation.status.${plan.status}`)} />
          {plan.estimatedTokensPerSecond !== null && (
            <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-text-soft">
              {t("hf.speed", { value: formatSpeed(plan.estimatedTokensPerSecond, locale) })}
              {plan.usability && (
                <Badge
                  label={t(`recommendation.usability.${plan.usability.level}`)}
                  tone={USABILITY_TONES[plan.usability.level]}
                />
              )}
            </span>
          )}
        </>
      ) : (
        <span className="text-xs text-muted">{note}</span>
      )}
    </span>
  );
}
