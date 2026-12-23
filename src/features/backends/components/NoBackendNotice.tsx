import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Notice } from "../../../components/Notice";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

// Shown where a missing llama-server would otherwise surface only as an error
export function NoBackendNotice({ onOpenSettings }: { onOpenSettings: () => void }) {
  const { t } = useTranslation();
  const { backend } = useRuntime();
  const { catalog, catalogError, checking, installing, install, loadCatalog } = useBackends();
  const missing = backend.status === "missing";

  useEffect(() => {
    if (missing && !catalog && !checking && !catalogError) void loadCatalog(false);
  }, [missing, catalog, checking, catalogError, loadCatalog]);

  if (!missing) return null;

  const action = installing ? (
    <Button primary disabled>
      {t("downloads.noBackend.installing")}
    </Button>
  ) : catalog ? (
    <Button primary onClick={() => void install(catalog.recommended, true)}>
      {t("downloads.noBackend.install")}
    </Button>
  ) : (
    // Without the catalog (offline, or GitHub unreachable) Settings explains what went wrong
    <Button onClick={onOpenSettings} disabled={checking}>
      {t("downloads.noBackend.settings")}
    </Button>
  );

  return (
    <Notice title={t("downloads.noBackend.title")} action={action}>
      <p>
        {catalog
          ? t("downloads.noBackend.body", { variant: variantLabel(catalog.recommended) })
          : t("downloads.noBackend.bodyNoCatalog")}
      </p>
    </Notice>
  );
}
