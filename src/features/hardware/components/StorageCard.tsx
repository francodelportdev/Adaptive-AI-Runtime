import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Card } from "../../../components/Card";
import { UsageBar } from "../../../components/UsageBar";
import type { DiskInfo } from "../types";
import { useFormatters } from "../useFormatters";
import { CardTag } from "./CardTag";
import { HeadlineValue } from "./HeadlineValue";
import { SectionErrorMessage } from "./SectionError";

export function StorageCard({ disks, error }: { disks: DiskInfo[]; error?: string }) {
  const { t } = useTranslation();
  const format = useFormatters();

  const deviceLabel = (disk: DiskInfo) => {
    const backing = disk.mapper?.backingDevices.join(", ");
    if (!disk.mapper || !backing) return format.text(disk.device);
    return disk.mapper.encrypted
      ? t("hardware.storage.encryptedVolume", { device: backing })
      : t("hardware.storage.mappedVolume", { device: backing });
  };
  const diskTags = (disk: DiskInfo) =>
    [
      disk.kind === "unknown" ? null : t(`hardware.storage.types.${disk.kind}`),
      disk.fileSystem,
      disk.removable ? t("hardware.storage.removable") : null,
    ]
      .filter(Boolean)
      .join(" · ");
  // With one disk the tag sits next to the card title
  const single = disks.length === 1 ? disks[0] : undefined;

  return (
    <Card title={t("hardware.sections.storage")} aside={single && <CardTag label={diskTags(single)} />}>
      {error !== undefined && <SectionErrorMessage message={error} />}
      {disks.length === 0 && error === undefined && (
        <p className="text-muted">{t("hardware.storage.none")}</p>
      )}
      <div className="flex flex-col divide-y divide-border">
        {disks.map((disk) => {
          const free = format.bytes(disk.freeBytes);
          const total = format.bytes(disk.totalBytes);
          return (
            <div
              key={`${disk.device}:${disk.mountPoints.join(",")}`}
              className="flex flex-col gap-3.5 py-3.5 first:pt-0 last:pb-0"
            >
              <div className="flex items-baseline justify-between gap-4">
                <HeadlineValue
                  value={t("hardware.free", { value: free })}
                  suffix={t("hardware.ofTotal", { value: total })}
                />
                {!single && <CardTag label={diskTags(disk)} />}
              </div>
              <UsageBar
                used={disk.totalBytes - disk.freeBytes}
                total={disk.totalBytes}
                label={t("hardware.storage.freeOf", { free, total })}
                className="bg-overhead"
              />
              <div className="flex items-center justify-between gap-4">
                <span className="min-w-0 truncate text-muted" title={disk.device}>
                  {deviceLabel(disk)}
                </span>
                <ul aria-label={t("hardware.storage.mountPoints")} className="flex flex-wrap justify-end gap-1.5">
                  {disk.mountPoints.map((mountPoint) => (
                    <li key={mountPoint} className="flex">
                      <Badge label={mountPoint} />
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          );
        })}
      </div>
    </Card>
  );
}
