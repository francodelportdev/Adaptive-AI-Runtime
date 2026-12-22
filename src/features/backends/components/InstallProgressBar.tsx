import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { UsageBar } from "../../../components/UsageBar";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

export function InstallProgressBar() {
  const { t, i18n } = useTranslation();
  const { installing, progress, cancelInstall } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (installing === null) return null;

  const variant = variantLabel(installing);
  const label = !progress
    ? t("backends.progress.preparing", { variant })
    : progress.phase === "downloading"
      ? t("backends.progress.downloading", {
          variant,
          received: formatBytes(progress.receivedBytes, locale),
          total: formatBytes(progress.totalBytes, locale),
        })
      : t(`backends.progress.${progress.phase}`, { variant });

  return (
    <div className="flex items-center gap-3">
      <div className="min-w-0 flex-1">
        <UsageBar
          role="progressbar"
          className="bg-accent"
          label={label}
          used={progress?.receivedBytes ?? 0}
          total={progress?.totalBytes ?? 0}
        />
        <p className="mt-1.5 tabular-nums text-xs text-muted">{label}</p>
      </div>
      <Button onClick={cancelInstall}>{t("backends.cancel")}</Button>
    </div>
  );
}
