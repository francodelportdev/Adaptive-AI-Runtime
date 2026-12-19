import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { StatTile } from "../../../components/StatTile";
import { StatusPill } from "../../../components/StatusPill";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";
import { BackendErrorMessage } from "./BackendErrorMessage";
import { InstallProgressBar } from "./InstallProgressBar";

export function RecommendedBackend() {
  const { t, i18n } = useTranslation();
  const { catalog, catalogError, checking, registry, installing, error, install } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const recommended = catalog?.variants.find((v) => v.id === catalog.recommended);
  const installed = registry.installed.find((b) => b.build === catalog?.build && b.variant === recommended?.id);

  const checksum = () => {
    if (installed) return t(installed.checksumVerified ? "backends.verified" : "backends.notVerified");
    return t(recommended?.hasChecksum ? "backends.checksumAvailable" : "backends.checksumMissing");
  };

  return (
    <Card
      title={t("backends.recommendedTitle")}
      aside={installed && <StatusPill tone="accent" label={t("backends.installed")} />}
    >
      {checking && !catalog && <p className="text-muted">{t("backends.loading")}</p>}
      {catalog && recommended && (
        <>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-1.5">
              <div className="flex flex-wrap items-baseline gap-x-3">
                <p className="font-heading text-[22px] leading-7 font-semibold">
                  {t("settings.llamaServer.name")} {variantLabel(recommended.id)}
                </p>
                <p className="font-mono text-xs text-muted">
                  {t("settings.llamaServer.build", { build: catalog.build })}
                </p>
              </div>
              <p className="text-text-soft">{t(`backends.reasons.${catalog.reason}`)}</p>
              {recommended.needsVendorRuntime && (
                <p className="text-xs text-muted">{t("backends.needsVendorRuntime")}</p>
              )}
            </div>
            {!installed && (
              <Button primary large disabled={installing !== null} onClick={() => void install(recommended.id, true)}>
                {t("backends.installRecommended")}
              </Button>
            )}
          </div>
          <dl className="grid grid-cols-2 gap-2.5">
            <StatTile label={t("backends.size")} value={formatBytes(recommended.sizeBytes, locale)} />
            <StatTile label={t("backends.checksum")} value={checksum()} text />
          </dl>
        </>
      )}
      {catalogError && <BackendErrorMessage error={catalogError} />}
      <InstallProgressBar />
      {error && <BackendErrorMessage error={error} />}
    </Card>
  );
}
