import type { TFunction } from "i18next";
import { formatBytes, formatDuration, formatPercent } from "../../lib/format";
import type { DownloadProgress } from "../hf/types";


// "45% · 3.2 MB/s · 2 min left"; speed and time appear once there is a measured speed
export function progressDetail(t: TFunction, progress: DownloadProgress, locale: string): string {
  const parts = [formatPercent(progress.receivedBytes, progress.totalBytes, locale)];
  if (progress.phase === "reconnecting" && progress.reconnect) {
    parts.push(
      t("downloads.reconnecting", { attempt: progress.reconnect.attempt, max: progress.reconnect.maxAttempts }),
    );
  } else if (progress.phase !== "downloading") {
    parts.push(t(`hf.progress.${progress.phase}`));
  } else if (progress.bytesPerSec !== null && progress.bytesPerSec > 0) {
    const left = Math.max(0, progress.totalBytes - progress.receivedBytes) / progress.bytesPerSec;
    parts.push(t("downloads.speed", { speed: formatBytes(progress.bytesPerSec, locale) }));
    parts.push(t("downloads.timeLeft", { time: formatDuration(left, locale) }));
  }
  return parts.join(" · ");
}
