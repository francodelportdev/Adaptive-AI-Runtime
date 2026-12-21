import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Card } from "../../../components/Card";
import { Notice } from "../../../components/Notice";
import { formatBytes } from "../../../lib/format";
import type { NavTarget } from "../../../pages/types";
import type { MachineSummary } from "../types";

interface MachineCardProps {
  summary: MachineSummary | null;
  error: string | null;
  onNavigate: (target: NavTarget) => void;
}

export function MachineCard({ summary, error, onNavigate }: MachineCardProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const billions = (value: number) => new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(value);

  if (error !== null) return <Card title={t("dashboard.machine.title")}><Alert message={t("dashboard.machine.error")} detail={error || null} /></Card>;
  if (!summary) {
    return (
      <Card title={t("dashboard.machine.title")}>
        <p role="status" className="text-muted">{t("dashboard.machine.loading")}</p>
      </Card>
    );
  }

  const parts = [
    summary.logicalCores !== null && t("dashboard.machine.threads", { count: summary.logicalCores }),
    formatBytes(summary.ramTotalBytes, locale),
    summary.gpuName !== null || summary.vramTotalBytes !== null
      ? t("dashboard.machine.gpu", {
          name: summary.gpuName ?? t("dashboard.machine.dedicatedGpu"),
          vram: summary.vramTotalBytes !== null ? formatBytes(summary.vramTotalBytes, locale) : "?",
        })
      : t("dashboard.machine.noGpu"),
  ].filter((part): part is string => typeof part === "string");
  const verdict =
    summary.denseBillions === null
      ? t("dashboard.machine.tooSmall")
      : summary.moeBillions !== null && summary.moeBillions > summary.denseBillions
        ? t("dashboard.machine.goodForMoe", { dense: billions(summary.denseBillions), moe: billions(summary.moeBillions) })
        : t("dashboard.machine.goodFor", { dense: billions(summary.denseBillions) });

  return (
    <Card title={t("dashboard.machine.title")}>
      <p className="text-base">
        <span className="text-text-soft">{parts.join(", ")}</span>
        {": "}
        <span className="font-medium">{verdict}</span>
      </p>
      <p className="text-xs text-muted">
        {t(
          summary.speedMeasured
            ? summary.denseLimitedBy === "speed"
              ? "dashboard.machine.basisSpeed"
              : "dashboard.machine.basisMemory"
            : "dashboard.machine.basisUnmeasured",
        )}
      </p>
      {summary.powerSaving !== null && (
        <Notice
          title={t("dashboard.machine.powerSaving.title")}
          action={undefined}
        >
          <p>{t("dashboard.machine.powerSaving.detail", { setting: summary.powerSaving })}</p>
        </Notice>
      )}
      {!summary.speedMeasured && (
        <button
          type="button"
          onClick={() => onNavigate({ page: "models", tab: "library" })}
          className="self-start text-xs text-accent hover:underline"
        >
          {t("dashboard.machine.measure")}
        </button>
      )}
    </Card>
  );
}
