import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

export function OtherVariants() {
  const { t, i18n } = useTranslation();
  const { catalog, registry, installing, install } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const others = catalog?.variants.filter((v) => v.id !== catalog.recommended) ?? [];
  if (!catalog || others.length === 0) return null;

  return (
    <Card title={t("backends.otherVariants")}>
      <ul className="flex flex-col gap-2.5">
        {others.map((variant) => {
          const installed = registry.installed.some((b) => b.build === catalog.build && b.variant === variant.id);
          return (
            <li key={variant.id} className="flex flex-col gap-1.5 rounded-tile bg-panel-2 p-3">
              <div className="flex items-center justify-between gap-3">
                <p className="font-medium">{variantLabel(variant.id)}</p>
                <Button disabled={installing !== null || installed} onClick={() => void install(variant.id)}>
                  {t(installed ? "backends.installed" : "backends.install")}
                </Button>
              </div>
              <p className="text-xs text-muted">
                {formatBytes(variant.sizeBytes, locale)} ·{" "}
                {t(variant.hasChecksum ? "backends.checksumAvailable" : "backends.checksumMissing")}
              </p>
              {variant.needsVendorRuntime && (
                <p className="text-xs text-muted">{t("backends.needsVendorRuntime")}</p>
              )}
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
