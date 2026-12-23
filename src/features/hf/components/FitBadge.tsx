import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { formatSpeed, formatTokensShort } from "../../../lib/format";
import { PLAN_STATUS_TONES } from "../../recommender/statusTones";
import type { QuickPlan } from "../types";

// How a repo's representative quantization would run here, in one line
export function FitBadge({ quick }: { quick: QuickPlan | null }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (!quick) return <Badge label={t("hf.fit.checking")} />;
  if (quick.incompatible) {
    return (
      <>
        <Badge label={t("hf.fit.incompatible")} tone="danger" />
        {quick.error && <Badge label={t(`hf.fit.reasons.${quick.error.kind}`, t("hf.fit.unknown"))} />}
      </>
    );
  }
  const plan = quick.plan;
  if (!plan) {
    if (!quick.quant) return <Badge label={t("hf.fit.noQuant")} />;
    const reason = quick.error ? t(`hf.fit.reasons.${quick.error.kind}`, t("hf.fit.unknown")) : t("hf.fit.unknown");
    return <Badge label={reason} tone="tight" />;
  }
  const speed = plan.estimatedTokensPerSecond;
  const runs = plan.status === "comfortable" || plan.status === "tight";
  return (
    <>
      <Badge
        label={t("hf.fit.status", { quant: quick.quant, status: t(`recommendation.status.${plan.status}`) })}
        tone={runs && !quick.fits ? "tight" : PLAN_STATUS_TONES[plan.status]}
      />
      {runs && !quick.fits && (
        <Badge label={t("hf.fit.smallContext", { tokens: formatTokensShort(plan.contextSize, locale) })} tone="tight" />
      )}
      {speed !== null && <Badge label={t("hf.fit.speed", { speed: formatSpeed(speed, locale) })} />}
    </>
  );
}
