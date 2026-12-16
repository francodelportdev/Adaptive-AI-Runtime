import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../components/Alert";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { StatusPill } from "../../components/StatusPill";
import type { RuntimeErrorInfo } from "../runtime/errors";
import { useRuntime } from "../runtime/RuntimeProvider";

export function LlamaServerSettings() {
  const { t } = useTranslation();
  const { backend, setBackendPath, refreshBackend } = useRuntime();
  const [saving, setSaving] = useState(false);
  const [rejected, setRejected] = useState<RuntimeErrorInfo | null>(null);

  const apply = async (path: string | null) => {
    setSaving(true);
    setRejected(await setBackendPath(path));
    setSaving(false);
  };

  const browse = async () => {
    const path = await open({ multiple: false, directory: false });
    if (path !== null) await apply(path);
  };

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
            <p className="text-label text-muted">{t(`settings.llamaServer.sources.${backend.info.source}`)}</p>
            <p className="font-mono text-xs break-all">{backend.info.path}</p>
          </div>
        </>
      )}

      <p className="text-text-soft">{t("settings.llamaServer.hint")}</p>

      {rejected && (
        <Alert
          message={`${t("settings.llamaServer.rejected")} ${t(`runtime.errors.${rejected.kind}`)}`}
          detail={rejected.message}
        />
      )}

      <div className="flex flex-wrap gap-2.5">
        <Button onClick={() => void browse()} disabled={saving}>
          {t("settings.llamaServer.browse")}
        </Button>
        {backend.status === "found" && backend.info.source === "settings" && (
          <Button onClick={() => void apply(null)} disabled={saving}>
            {t("settings.llamaServer.useSystemPath")}
          </Button>
        )}
        <Button onClick={refreshBackend} disabled={saving}>
          {t("settings.llamaServer.recheck")}
        </Button>
      </div>
    </Card>
  );
}
