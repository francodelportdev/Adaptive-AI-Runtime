import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { StatusText } from "../../../components/StatusPill";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

export function InstalledBackends() {
  const { t, i18n } = useTranslation();
  const { catalog, catalogError, checking, registry, installing, loadCatalog, setActive, uninstall } = useBackends();
  const { running } = useBenchmark();
  const overridden = useRuntime().customPath !== null;
  const [checked, setChecked] = useState(false);
  const date = (unix: number) =>
    new Intl.DateTimeFormat(i18n.resolvedLanguage, { dateStyle: "medium" }).format(unix * 1000);

  const activeBuild = registry.installed.find((b) => b.id === registry.active)?.build;
  const updateResult = (latest: number) => {
    if (activeBuild === undefined) return t("backends.updates.noneActive", { latest });
    return activeBuild < latest
      ? t("backends.updates.available", { latest, current: activeBuild })
      : t("backends.updates.upToDate", { current: activeBuild });
  };

  return (
    <Card
      title={t("backends.installedTitle")}
      aside={
        <Button
          disabled={checking || installing !== null}
          onClick={() => void loadCatalog(true).then(() => setChecked(true))}
        >
          {t(checking ? "backends.updates.checking" : "backends.updates.check")}
        </Button>
      }
    >
      {catalog && !checking && !catalogError && (checked || (activeBuild ?? catalog.build) < catalog.build) && (
        <p role="status" className="text-text-soft">
          {updateResult(catalog.build)}
        </p>
      )}
      {registry.installed.length === 0 && <p className="text-muted">{t("backends.noneInstalled")}</p>}
      {registry.installed.length > 0 && (
        <ul className="flex flex-col divide-y divide-border border-t border-border">
          {registry.installed.map((backend) => {
            const active = backend.id === registry.active;
            return (
              <li key={backend.id} className="flex items-center justify-between gap-4 pt-3 not-last:pb-3">
                <div className="flex min-w-0 flex-col gap-0.5">
                  <div className="flex flex-wrap items-center gap-2.5">
                    <p className="font-medium" title={backend.serverPath}>
                      {t("backends.buildVariant", { build: backend.build, variant: variantLabel(backend.variant) })}
                    </p>
                    {active && (
                      <StatusText
                        tone={overridden ? "neutral" : "accent"}
                        label={t(overridden ? "backends.activeOverridden" : "backends.active")}
                      />
                    )}
                    {backend.id === registry.previous && <Badge label={t("backends.previous")} />}
                    {!backend.checksumVerified && <Badge label={t("backends.unverifiedBadge")} tone="danger" />}
                  </div>
                  <p className="text-xs text-muted">
                    {t("backends.installedOn", { date: date(backend.installedAtUnix) })} ·{" "}
                    {t(backend.checksumVerified ? "backends.verified" : "backends.notVerified")}
                  </p>
                  {backend.devices?.map((device) => (
                    <p key={device} className="truncate tabular-nums text-xs text-muted" title={device}>
                      {device}
                    </p>
                  ))}
                </div>
                <div className="flex shrink-0 gap-2">
                  {!active && (
                    <Button disabled={installing !== null} onClick={() => void setActive(backend.id)}>
                      {t("backends.setActive")}
                    </Button>
                  )}
                  <Button danger disabled={installing !== null || running !== null} onClick={() => void uninstall(backend.id)}>
                    {t("backends.uninstall")}
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}
