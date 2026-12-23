import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { StatusText } from "../../../components/StatusPill";
import { formatBytes, formatSpeed, formatTokensShort } from "../../../lib/format";
import { UsabilityLabel } from "../../recommender/components/UsabilityLabel";
import { PLAN_STATUS_TONES } from "../../recommender/statusTones";
import type { QuantPlan } from "../types";

// Below this window width size and quality move under the quant name, so the table never
// needs to scroll sideways
const WIDE = "max-[1199px]:hidden";
const NARROW = "min-[1200px]:hidden";

interface QuantTableProps {
  quants: QuantPlan[];
  recommended: string | null;
  // Quantizations already in the library or partly downloaded
  downloaded: Set<string>;
  paused: Set<string>;
  busy: boolean;
  // Bytes per second measured in RAM on this machine
  bandwidth: number | null;
  onDownload: (quant: string) => void;
}

export function QuantTable({ quants, recommended, downloaded, paused, busy, bandwidth, onDownload }: QuantTableProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  // A plan that only uses the GPU can have an estimate without a RAM measurement
  const showSpeed = bandwidth !== null || quants.some((q) => q.estimatedTokensPerSecond !== null);

  return (
    <table className="w-full border-separate border-spacing-y-1.5 text-left">
      <thead>
        <tr className="text-label tracking-[0.08em] text-muted uppercase">
          <th scope="col" className="px-3 font-semibold">{t("hf.table.quant")}</th>
          <th scope="col" className={`px-3 font-semibold ${WIDE}`}>{t("hf.table.size")}</th>
          <th scope="col" className={`px-3 font-semibold ${WIDE}`}>{t("hf.table.quality")}</th>
          <th scope="col" className="px-3 font-semibold">{t("hf.table.plan")}</th>
          {showSpeed && (
            <th scope="col" className="px-3 font-semibold">
              {t("hf.table.speed")}
            </th>
          )}
          <th scope="col" className="px-3">
            <span className="sr-only">{t("hf.table.actions")}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {quants.map((quant) => {
          const isRecommended = quant.quant === recommended;
          const cell = `px-3 py-2.5 ${isRecommended ? "bg-active" : "bg-panel-2"}`;
          const plan = quant.plan;
          return (
            <tr key={quant.quant} aria-label={isRecommended ? t("hf.recommended") : undefined}>
              <th
                scope="row"
                className={`${cell} rounded-l-tile border-y border-l tabular-nums text-xs font-semibold ${
                  isRecommended ? "border-accent" : "border-transparent"
                }`}
              >
                <span className="flex flex-col items-start gap-1.5">
                  {quant.quant}
                  {/* Narrow windows fold size and quality in here instead of their own columns */}
                  <span className={`flex flex-col gap-0.5 font-normal ${NARROW}`}>
                    <span>
                      {formatBytes(quant.sizeBytes, locale)}
                      {quant.fileCount > 1 && ` · ${t("hf.parts", { count: quant.fileCount })}`}
                    </span>
                    <span className="font-medium">{t(`hf.quality.${quant.quality}.label`)}</span>
                    <span className="text-muted">{t(`hf.quality.${quant.quality}.note`)}</span>
                  </span>
                  {isRecommended && <Badge label={t("hf.recommended")} tone="accent" />}
                </span>
              </th>
              <td className={`${cell} ${WIDE} border-y tabular-nums text-xs ${isRecommended ? "border-accent" : "border-transparent"}`}>
                {formatBytes(quant.sizeBytes, locale)}
                {quant.fileCount > 1 && (
                  <span className="block text-muted">{t("hf.parts", { count: quant.fileCount })}</span>
                )}
              </td>
              <td className={`${cell} ${WIDE} border-y ${isRecommended ? "border-accent" : "border-transparent"}`}>
                <span className="block text-xs font-medium">{t(`hf.quality.${quant.quality}.label`)}</span>
                <span className="block text-xs text-muted">{t(`hf.quality.${quant.quality}.note`)}</span>
              </td>
              <td className={`${cell} border-y ${isRecommended ? "border-accent" : "border-transparent"}`}>
                {plan ? (
                  <span className="flex flex-col gap-1">
                    <StatusText
                      tone={PLAN_STATUS_TONES[plan.status]}
                      label={t(`recommendation.status.${plan.status}`)}
                    />
                    <span className="tabular-nums text-xs text-muted">
                      {t("hf.context", { value: formatTokensShort(plan.contextSize, locale) })} ·{" "}
                      {t(`recommendation.devices.${plan.deviceMode}`)}
                    </span>
                  </span>
                ) : (
                  <span className="text-xs text-muted" title={quant.error?.message ?? undefined}>
                    {quant.error
                      ? t(`hf.fit.reasons.${quant.error.kind}`, t("hf.planFailed"))
                      : t("hf.planUnavailable")}
                  </span>
                )}
              </td>
              {showSpeed && (
                <td className={`${cell} border-y tabular-nums text-xs ${isRecommended ? "border-accent" : "border-transparent"}`}>
                  {quant.estimatedTokensPerSecond === null
                    ? "—"
                    : t("hf.speed", { value: formatSpeed(quant.estimatedTokensPerSecond, locale) })}
                  {plan?.usability && (
                    <span className="mt-1 block">
                      <UsabilityLabel usability={plan.usability} />
                    </span>
                  )}
                </td>
              )}
              <td
                className={`${cell} rounded-r-tile border-y border-r text-right ${
                  isRecommended ? "border-accent" : "border-transparent"
                }`}
              >
                {downloaded.has(quant.quant) ? (
                  <span className="text-xs text-accent">{t("hf.inLibrary")}</span>
                ) : (
                  <Button primary={isRecommended} disabled={busy} onClick={() => onDownload(quant.quant)}>
                    {t(paused.has(quant.quant) ? "hf.resume" : "hf.download")}
                  </Button>
                )}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
