import { useTranslation } from "react-i18next";
import { Alert } from "../components/Alert";
import { Button } from "../components/Button";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { CpuCard } from "../features/hardware/components/CpuCard";
import { GpuCard } from "../features/hardware/components/GpuCard";
import { InferenceProfile } from "../features/hardware/components/InferenceProfile";
import { MemoryCard } from "../features/hardware/components/MemoryCard";
import { PowerNotice } from "../features/hardware/components/PowerNotice";
import { StorageCard } from "../features/hardware/components/StorageCard";
import type { HardwareSection } from "../features/hardware/types";
import { useFormatters } from "../features/hardware/useFormatters";
import { useHardwareInfo } from "../features/hardware/useHardwareInfo";

export function HardwarePage() {
  const { t } = useTranslation();
  const format = useFormatters();
  const { data, detectedAt, loading, error, refresh } = useHardwareInfo();

  const sectionError = (section: HardwareSection) =>
    data?.errors.find((e) => e.section === section)?.message;

  return (
    <>
      <PageHeader title={t("nav.hardware")}>
        {detectedAt && (
          <span className="text-xs text-muted">
            {t("hardware.detectedAt", { time: format.time(detectedAt) })}
          </span>
        )}
        <Button onClick={refresh} disabled={loading}>
          {loading && data ? t("hardware.refreshing") : t("hardware.refresh")}
        </Button>
      </PageHeader>

      <PageBody>
        {error && <Alert message={t("hardware.loadError")} detail={error.message} />}
        {loading && !data && <p className="text-muted">{t("hardware.loading")}</p>}
        {data && (
          <>
            <PowerNotice power={data.power} />
            <InferenceProfile hardware={data} />
            <div className="grid flex-1 grid-cols-2 gap-4">
              <CpuCard cpu={data.cpu} error={sectionError("cpu")} />
              <MemoryCard memory={data.memory} error={sectionError("memory")} />
              <GpuCard gpus={data.gpus} error={sectionError("gpu")} />
              <StorageCard disks={data.disks} error={sectionError("storage")} />
            </div>
          </>
        )}
      </PageBody>
    </>
  );
}
