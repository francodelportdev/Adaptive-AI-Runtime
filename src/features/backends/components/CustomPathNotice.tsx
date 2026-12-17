import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import type { RuntimeErrorInfo } from "../../runtime/errors";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

interface CustomPathNoticeProps {
  // Variant the run plan suggests instead of the custom server
  suggestedVariant?: string;
  onCleared?: () => void;
}

export function CustomPathNotice({ suggestedVariant, onCleared }: CustomPathNoticeProps) {
  const { t } = useTranslation();
  const { customPath, setBackendPath } = useRuntime();
  const { registry } = useBackends();
  const [clearing, setClearing] = useState(false);
  const [error, setError] = useState<RuntimeErrorInfo | null>(null);
  const active = registry.installed.find((b) => b.id === registry.active);

  const switchToManaged = async () => {
    setClearing(true);
    const result = await setBackendPath(null);
    setError(result);
    setClearing(false);
    if (!result) onCleared?.();
  };

  return (
    <>
      {customPath !== null && (
        <section
          aria-label={t("backends.customPath.title")}
          className="flex items-center justify-between gap-4 rounded-tile border border-tight/30 bg-tight/10 px-4 py-3"
        >
          <div className="flex min-w-0 flex-col gap-1 text-text-soft">
            <p className="font-medium text-tight">{t("backends.customPath.title")}</p>
            <p className="truncate font-mono text-xs text-muted" title={customPath}>
              {customPath}
            </p>
            <p>
              {suggestedVariant
                ? t("backends.customPath.clearForVariant", { variant: suggestedVariant })
                : t("backends.customPath.overrides")}
            </p>
            <p>
              {active
                ? t("backends.customPath.managedReady", { build: active.build, variant: variantLabel(active.variant) })
                : t("backends.customPath.noManaged")}
            </p>
          </div>
          {active && (
            <Button disabled={clearing} onClick={() => void switchToManaged()}>
              {t("backends.customPath.useManaged")}
            </Button>
          )}
        </section>
      )}
      {error && <Alert message={t(`runtime.errors.${error.kind}`)} detail={error.message} />}
    </>
  );
}
