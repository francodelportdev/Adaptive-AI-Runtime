import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import type { RuntimeErrorInfo } from "../../runtime/errors";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";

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
        <div className="flex items-center justify-between gap-4 rounded-md border border-amber-800 bg-amber-950/30 px-3 py-2.5">
          <div className="min-w-0 text-xs text-neutral-300">
            <p className="text-sm font-medium text-amber-300">{t("backends.customPath.title")}</p>
            <p className="truncate font-mono text-neutral-400" title={customPath}>
              {customPath}
            </p>
            <p className="mt-1">
              {suggestedVariant
                ? t("backends.customPath.clearForVariant", { variant: suggestedVariant })
                : t("backends.customPath.overrides")}
            </p>
            <p>
              {active
                ? t("backends.customPath.managedReady", { build: active.build, variant: active.variant })
                : t("backends.customPath.noManaged")}
            </p>
          </div>
          {active && (
            <Button disabled={clearing} onClick={() => void switchToManaged()}>
              {t("backends.customPath.useManaged")}
            </Button>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="text-xs text-red-400">
          {t(`runtime.errors.${error.kind}`)}
        </p>
      )}
    </>
  );
}
