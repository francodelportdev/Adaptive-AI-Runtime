import { CircleCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { StatusPill } from "../../../components/StatusPill";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";
import { useRecommendedInUse } from "../useRecommendedInUse";
import { variantLabel } from "../variantLabel";

export function CurrentBackend() {
  const { t } = useTranslation();
  const { backend } = useRuntime();
  const { catalog, registry, installing, install } = useBackends();
  const recommended = useRecommendedInUse();
  const active = registry.installed.find((b) => b.id === registry.active);
  const managed = backend.status === "found" && backend.info.source === "managed" ? active : undefined;

  return (
    <Card
      title={t("settings.llamaServer.title")}
      aside={
        backend.status === "found" ? (
          <StatusPill tone="accent" label={t("settings.llamaServer.active")} />
        ) : backend.status === "missing" ? (
          <StatusPill tone="danger" label={t("settings.llamaServer.unavailable")} />
        ) : undefined
      }
    >
      {backend.status === "checking" && <p className="text-muted">{t("settings.llamaServer.checking")}</p>}
      {backend.status === "missing" && (
        <Alert message={t(`runtime.errors.${backend.error.kind}`)} detail={backend.error.message} />
      )}
      {backend.status === "found" && (
        <>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-1.5">
              <div className="flex flex-wrap items-baseline gap-x-3">
                <p className="font-heading text-[22px] leading-7 font-semibold">
                  {t("settings.llamaServer.name")} {managed && variantLabel(managed.variant)}
                </p>
                <p className="text-xs text-muted">
                  {backend.info.build === null
                    ? t("settings.llamaServer.unknownBuild")
                    : t("settings.llamaServer.build", { build: backend.info.build })}
                  {backend.info.commit && (
                    <>
                      {" · "}
                      <span className="font-mono">{backend.info.commit}</span>
                    </>
                  )}
                </p>
              </div>
              {recommended && catalog && (
                <>
                  <p className="flex items-center gap-2 font-medium text-accent">
                    <CircleCheck aria-hidden="true" className="size-4 shrink-0" />
                    {t("backends.usingRecommended")}
                  </p>
                  <p className="text-text-soft">{t(`backends.reasons.${catalog.reason}`)}</p>
                </>
              )}
            </div>
            {recommended && catalog && recommended.build < catalog.build && (
              <Button primary disabled={installing !== null} onClick={() => void install(catalog.recommended, true)}>
                {t("backends.updateTo", { build: catalog.build })}
              </Button>
            )}
          </div>
          <div className="flex flex-col gap-1 rounded-tile bg-panel-2 px-3.5 py-3">
            <p className="text-label text-muted">
              {t("settings.llamaServer.activeSource", {
                source: t(`settings.llamaServer.sources.${backend.info.source}`),
              })}
            </p>
            <p className="font-mono text-xs break-all">{backend.info.path}</p>
          </div>
        </>
      )}
    </Card>
  );
}
