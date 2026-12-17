import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { CurrentBackend } from "../../settings/CurrentBackend";
import { LlamaServerSettings } from "../../settings/LlamaServerSettings";
import { useBackends } from "../BackendsProvider";
import { BackendCatalogView } from "./BackendCatalogView";
import { BackendErrorMessage } from "./BackendErrorMessage";
import { InstalledBackends } from "./InstalledBackends";
import { InstallProgressBar } from "./InstallProgressBar";

export function BackendsSettings() {
  const { t } = useTranslation();
  const { backend } = useRuntime();
  const { catalog, catalogError, checking, registry, installing, error, loadCatalog } = useBackends();
  const [checked, setChecked] = useState(false);

  useEffect(() => {
    void loadCatalog(false);
  }, [loadCatalog]);

  const activeBuild = registry.installed.find((b) => b.id === registry.active)?.build;
  const updateResult = (latest: number) => {
    if (activeBuild === undefined) return t("backends.updates.noneActive", { latest });
    return activeBuild < latest
      ? t("backends.updates.available", { latest, current: activeBuild })
      : t("backends.updates.upToDate", { current: activeBuild });
  };

  return (
    <div className="flex flex-col gap-4">
      <div>
        <h2 className="text-sm font-medium text-neutral-200">{t("backends.title")}</h2>
        <p className="text-xs text-neutral-500">{t("backends.hint")}</p>
      </div>

      <CurrentBackend />
      {backend.status === "found" && backend.info.source === "settings" && registry.active && (
        <p className="text-xs text-amber-400">{t("backends.customPathWins")}</p>
      )}

      {checking && !catalog && <p className="text-sm text-neutral-400">{t("backends.loading")}</p>}
      {catalog && <BackendCatalogView catalog={catalog} />}
      <InstallProgressBar />
      {error && <BackendErrorMessage error={error} />}

      <InstalledBackends />

      <div className="flex flex-wrap items-center gap-3">
        <Button
          disabled={checking || installing !== null}
          onClick={() => void loadCatalog(true).then(() => setChecked(true))}
        >
          {t(checking ? "backends.updates.checking" : "backends.updates.check")}
        </Button>
        {catalog && !checking && !catalogError && (checked || (activeBuild ?? catalog.build) < catalog.build) && (
          <p className="text-xs text-neutral-400">{updateResult(catalog.build)}</p>
        )}
      </div>
      {catalogError && <BackendErrorMessage error={catalogError} />}

      <details className="border-t border-neutral-800 pt-3">
        <summary className="cursor-pointer text-sm text-neutral-400 hover:text-neutral-200">
          {t("backends.advanced")}
        </summary>
        <div className="mt-3">
          <LlamaServerSettings />
        </div>
      </details>
    </div>
  );
}
