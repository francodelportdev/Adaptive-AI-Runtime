import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import { InfoList } from "../../../components/InfoList";
import { inferenceGpu } from "../inference";
import type { GpuInfo } from "../types";
import { useFormatters } from "../useFormatters";
import { CardTag } from "./CardTag";
import { HeadlineValue } from "./HeadlineValue";
import { SectionErrorMessage } from "./SectionError";

export function GpuCard({ gpus, error }: { gpus: GpuInfo[]; error?: string }) {
  const { t } = useTranslation();
  const format = useFormatters();
  const usedGpu = inferenceGpu(gpus);

  // With one GPU the tag sits next to the card title
  const single = gpus.length === 1 ? gpus[0] : undefined;
  const sourceLabel = (gpu: GpuInfo) => t(`hardware.gpu.sources.${gpu.source}`);

  const vramItems = (gpu: GpuInfo) =>
    gpu.memoryType === "shared"
      ? [{ label: t("hardware.gpu.vramTotal"), value: t("hardware.gpu.usesSystemRam") }]
      : [
          { label: t("hardware.gpu.vramTotal"), value: format.bytes(gpu.vramTotalBytes) },
          { label: t("hardware.gpu.vramAvailable"), value: format.bytes(gpu.vramAvailableBytes) },
        ];

  return (
    <Card title={t("hardware.sections.gpu")} aside={single && <CardTag label={sourceLabel(single)} />}>
      {error !== undefined && <SectionErrorMessage message={error} />}
      {gpus.length === 0 && error === undefined && <p className="text-muted">{t("hardware.gpu.none")}</p>}
      <div className="flex flex-col divide-y divide-border">
        {gpus.map((gpu, index) => (
          <div
            key={index}
            className="flex flex-col gap-3.5 py-3.5 first:pt-0 last:pb-0"
          >
            <div className="flex items-baseline justify-between gap-4">
              <HeadlineValue value={format.text(gpu.name)} />
              {!single && <CardTag label={sourceLabel(gpu)} />}
            </div>
            <InfoList
              items={[
                { label: t("hardware.gpu.vendor"), value: t(`hardware.gpu.vendors.${gpu.vendor}`) },
                { label: t("hardware.gpu.memoryType"), value: t(`hardware.gpu.memoryTypes.${gpu.memoryType}`) },
                ...vramItems(gpu),
                {
                  label: t("hardware.gpu.usedForInference"),
                  value: t(gpu === usedGpu ? "hardware.yes" : "hardware.no"),
                },
              ]}
            />
          </div>
        ))}
      </div>
    </Card>
  );
}
