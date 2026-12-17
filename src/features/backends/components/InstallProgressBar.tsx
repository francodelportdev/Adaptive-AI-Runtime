import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../BackendsProvider";

export function InstallProgressBar() {
  const { t, i18n } = useTranslation();
  const { installing, progress, cancelInstall } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (installing === null) return null;

  const percent = progress && progress.totalBytes > 0 ? (progress.receivedBytes / progress.totalBytes) * 100 : 0;
  const label = !progress
    ? t("backends.progress.preparing", { variant: installing })
    : progress.phase === "downloading"
      ? t("backends.progress.downloading", {
          variant: installing,
          received: formatBytes(progress.receivedBytes, locale),
          total: formatBytes(progress.totalBytes, locale),
        })
      : t(`backends.progress.${progress.phase}`, { variant: installing });

  return (
    <div className="flex items-center gap-3">
      <div className="min-w-0 flex-1">
        <div
          role="progressbar"
          aria-label={label}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(percent)}
          className="h-1.5 overflow-hidden rounded-full bg-neutral-800"
        >
          <div className="h-full bg-sky-500" style={{ width: `${percent}%` }} />
        </div>
        <p className="mt-1 text-xs text-neutral-400 tabular-nums">{label}</p>
      </div>
      <Button onClick={cancelInstall}>{t("backends.cancel")}</Button>
    </div>
  );
}
