import { useTranslation } from "react-i18next";
import { formatTokensShort } from "../../../lib/format";
import type { Recommendation } from "../types";

// Says which rule picked the quant and what it trades against the alternative
export function RecommendationText({ recommendation }: { recommendation: Recommendation }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { quant, rule, tradeoff } = recommendation;
  const status = t(`recommendation.status.${recommendation.status}`);
  const ctx = (tokens: number) => formatTokensShort(tokens, locale);

  const reason =
    rule.kind === "keepsSpeed"
      ? t("hf.reason.keepsSpeed", { quant, status, min: rule.minSpeedSharePercent })
      : rule.kind === "balanced"
        ? t("hf.reason.balanced", { quant, status, ceiling: rule.ceiling })
        : t(`hf.reason.${rule.kind}`, { quant, status });

  let tradeoffText: string | null = null;
  if (tradeoff) {
    const change = tradeoff.speedChangePercent;
    const parts = [
      t(`hf.tradeoff.quality.${tradeoff.quality}`),
      change === 0
        ? t("hf.tradeoff.sameSpeed")
        : t(change > 0 ? "hf.tradeoff.faster" : "hf.tradeoff.slower", { percent: Math.abs(change) }),
      tradeoff.contextSize === tradeoff.comparedContextSize
        ? t("hf.tradeoff.sameContext", { size: ctx(tradeoff.contextSize) })
        : t("hf.tradeoff.context", {
            size: ctx(tradeoff.contextSize),
            other: ctx(tradeoff.comparedContextSize),
          }),
    ];
    tradeoffText = t("hf.tradeoff.summary", { quant, other: tradeoff.comparedTo, parts: parts.join(", ") });
  }

  return (
    <div className="flex flex-col gap-1">
      <p className="text-text-soft">{reason}</p>
      {tradeoffText && <p className="font-medium text-text">{tradeoffText}</p>}
      {(recommendation.quality === "low" || recommendation.quality === "veryLow") && (
        <p className="font-medium text-tight">
          {t("hf.qualityWarning", {
            quant,
            tier: t(`hf.quality.${recommendation.quality}.label`).toLocaleLowerCase(locale),
            note: t(`hf.quality.${recommendation.quality}.note`),
          })}
        </p>
      )}
    </div>
  );
}
