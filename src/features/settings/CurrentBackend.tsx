import { useTranslation } from "react-i18next";
import { Alert } from "../../components/Alert";
import { Card } from "../../components/Card";
import { StatusPill } from "../../components/StatusPill";
import { useRuntime } from "../runtime/RuntimeProvider";

export function CurrentBackend() {
  const { t } = useTranslation();
  const { backend } = useRuntime();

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
          <div className="flex flex-wrap items-baseline gap-x-3">
            <p className="font-heading text-[22px] leading-7 font-semibold">{t("settings.llamaServer.name")}</p>
            <p className="font-mono text-xs text-muted">
              {backend.info.build === null
                ? t("settings.llamaServer.unknownBuild")
                : t("settings.llamaServer.build", { build: backend.info.build })}
              {backend.info.commit && ` · ${backend.info.commit}`}
            </p>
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
