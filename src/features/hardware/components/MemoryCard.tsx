import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import { InfoList } from "../../../components/InfoList";
import { UsageBar } from "../../../components/UsageBar";
import type { MemoryInfo, SwapInfo } from "../types";
import { useFormatters } from "../useFormatters";
import { HeadlineValue } from "./HeadlineValue";
import { SectionErrorMessage } from "./SectionError";

export function MemoryCard({ memory, error }: { memory: MemoryInfo | null; error?: string }) {
  const { t } = useTranslation();
  const format = useFormatters();

  const swapValue = (swap: SwapInfo | null) => {
    if (swap === null) return format.text(null);
    if (swap.totalBytes === 0) return t("hardware.memory.noSwap");
    return t("hardware.memory.swapValue", {
      free: format.bytes(swap.freeBytes),
      total: format.bytes(swap.totalBytes),
    });
  };
  const used = memory ? memory.totalBytes - memory.availableBytes : 0;
  const hasSwap = [memory?.diskSwap, memory?.zramSwap].some((swap) => swap && swap.totalBytes > 0);

  return (
    <Card title={t("hardware.sections.memory")}>
      {error !== undefined && <SectionErrorMessage message={error} />}
      {memory && (
        <>
          <HeadlineValue
            value={t("hardware.free", { value: format.bytes(memory.availableBytes) })}
            suffix={t("hardware.ofTotal", { value: format.bytes(memory.totalBytes) })}
          />
          <UsageBar
            used={used}
            total={memory.totalBytes}
            label={t("hardware.memory.usage", { percent: format.percent(used, memory.totalBytes) })}
          />
          <InfoList
            items={[
              { label: t("hardware.memory.diskSwap"), value: swapValue(memory.diskSwap) },
              ...(memory.zramSwap
                ? [{ label: t("hardware.memory.zramSwap"), value: swapValue(memory.zramSwap) }]
                : []),
            ]}
          />
          {hasSwap && <p className="text-xs text-muted">{t("hardware.memory.swapNotUsed")}</p>}
        </>
      )}
    </Card>
  );
}
