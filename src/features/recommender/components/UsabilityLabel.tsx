import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { formatDuration } from "../../../lib/format";
import { USABILITY_TONES } from "../statusTones";
import type { Usability } from "../types";

// What the estimated speed means in practice, with the wait when replies are slow
export function UsabilityLabel({ usability }: { usability: Usability }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { level, replyTokens, replySeconds } = usability;

  return (
    <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1 font-sans text-xs">
      <Badge label={t(`recommendation.usability.${level}`)} tone={USABILITY_TONES[level]} />
      {(level === "slow" || level === "batchOnly") && (
        <span className="text-muted">
          {t("recommendation.usability.reply", {
            tokens: replyTokens,
            time: formatDuration(replySeconds, locale),
          })}
        </span>
      )}
    </span>
  );
}
