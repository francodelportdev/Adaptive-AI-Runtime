import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import type { RuntimeErrorInfo } from "../../runtime/errors";
import { useRuntime } from "../../runtime/RuntimeProvider";

export function CustomServerSettings() {
  const { t } = useTranslation();
  const { customPath, setBackendPath, refreshBackend } = useRuntime();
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
    <Card title={t("settings.llamaServer.label")}>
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
        {customPath !== null && (
          <Button onClick={() => void apply(null)} disabled={saving}>
            {t("settings.llamaServer.clearCustomPath")}
          </Button>
        )}
        <Button onClick={refreshBackend} disabled={saving}>
          {t("settings.llamaServer.recheck")}
        </Button>
      </div>
    </Card>
  );
}
