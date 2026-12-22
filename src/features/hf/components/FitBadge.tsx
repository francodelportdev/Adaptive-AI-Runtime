import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { formatSpeed } from "../../../lib/format";
import { PLAN_STATUS_TONES } from "../../recommender/statusTones";
import type { QuickPlan } from "../types";

// How a repo's representative quantization would run here, in one line
export function FitBadge({ quick }: { quick: QuickPlan | null }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (!quick) return <Badge label={t("hf.fit.checking")} />;
  const plan = quick.plan;
  if (!plan) return <Badge label={t(quick.quant ? "hf.fit.unknown" : "hf.fit.noQuant")} />;
  const speed = plan.estimatedTokensPerSecond;
  return (
    <>
      <Badge
        label={t("hf.fit.status", { quant: quick.quant, status: t(`recommendation.status.${plan.status}`) })}
        tone={PLAN_STATUS_TONES[plan.status]}
      />
      {speed !== null && <Badge label={t("hf.fit.speed", { speed: formatSpeed(speed, locale) })} />}
    </>
  );
}
