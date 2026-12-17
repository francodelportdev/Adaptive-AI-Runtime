import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/Button";
import type { RuntimeErrorInfo } from "../runtime/errors";
import { useRuntime } from "../runtime/RuntimeProvider";

export function LlamaServerSettings() {
  const { t } = useTranslation();
  const { backend, setBackendPath, refreshBackend } = useRuntime();
  const [saving, setSaving] = useState(false);
  const [rejected, setRejected] = useState<RuntimeErrorInfo | null>(null);

  // A saved path that stopped working is reported as invalid, and must still be clearable
  const usesCustomPath =
    (backend.status === "found" && backend.info.source === "settings") ||
    (backend.status === "missing" && backend.error.kind === "backendInvalid");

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
    <div className="flex flex-col gap-3">
      <div>
        <p className="text-sm font-medium text-neutral-200">{t("settings.llamaServer.label")}</p>
        <p className="text-xs text-neutral-500">{t("settings.llamaServer.hint")}</p>
      </div>

      {rejected && (
        <p role="alert" className="text-xs text-red-400">
          {t("settings.llamaServer.rejected")} {t(`runtime.errors.${rejected.kind}`)}
          {rejected.message && <span className="mt-0.5 block font-mono">{rejected.message}</span>}
        </p>
      )}

      <div className="flex flex-wrap gap-2">
        <Button onClick={() => void browse()} disabled={saving}>
          {t("settings.llamaServer.browse")}
        </Button>
        {usesCustomPath && (
          <Button onClick={() => void apply(null)} disabled={saving}>
            {t("settings.llamaServer.clearCustomPath")}
          </Button>
        )}
        <Button onClick={refreshBackend} disabled={saving}>
          {t("settings.llamaServer.recheck")}
        </Button>
      </div>
    </div>
  );
}
