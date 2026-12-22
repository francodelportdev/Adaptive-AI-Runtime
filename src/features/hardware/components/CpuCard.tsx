import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Card } from "../../../components/Card";
import { StatTile } from "../../../components/StatTile";
import { checkedSimd } from "../inference";
import type { CpuInfo } from "../types";
import { useFormatters } from "../useFormatters";
import { CardTag } from "./CardTag";
import { HeadlineValue } from "./HeadlineValue";
import { SectionErrorMessage } from "./SectionError";

export function CpuCard({ cpu, error }: { cpu: CpuInfo | null; error?: string }) {
  const { t } = useTranslation();
  const format = useFormatters();

  return (
    <Card title={t("hardware.sections.cpu")} aside={cpu && <CardTag label={cpu.architecture} />}>
      {error !== undefined && <SectionErrorMessage message={error} />}
      {cpu && (
        <>
          <HeadlineValue value={format.text(cpu.brand)} />
          <dl className="grid grid-cols-3 gap-2.5">
            <StatTile label={t("hardware.cpu.physicalCores")} value={format.text(cpu.physicalCores)} />
            <StatTile label={t("hardware.cpu.logicalCores")} value={format.text(cpu.logicalCores)} />
            <StatTile label={t("hardware.cpu.baseFrequency")} {...(cpu.baseFrequencyMhz === null
                ? { value: format.text(null), text: true }
                : { value: format.gigahertz(cpu.baseFrequencyMhz), suffix: " GHz" })} />
          </dl>
          <ul aria-label={t("hardware.cpu.simd")} className="flex flex-wrap gap-1.5">
            {checkedSimd(cpu).map((feature) => (
              <li key={feature} className="flex">
                {cpu.simd.includes(feature) ? (
                  <Badge label={feature} tone="accent" />
                ) : (
                  <span className="rounded-md border border-border-strong px-2 py-[3px] tabular-nums text-label text-muted">
                    {feature} <span aria-hidden="true">✕</span>
                    <span className="sr-only">{t("hardware.cpu.notSupported")}</span>
                  </span>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </Card>
  );
}
