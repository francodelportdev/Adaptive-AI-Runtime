import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../BackendsProvider";
import type { BackendCatalog, VariantInfo } from "../types";

export function BackendCatalogView({ catalog }: { catalog: BackendCatalog }) {
  const { t, i18n } = useTranslation();
  const { registry, installing, install } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const recommended = catalog.variants.find((v) => v.id === catalog.recommended);
  const others = catalog.variants.filter((v) => v.id !== catalog.recommended);

  const isInstalled = (variant: VariantInfo) =>
    registry.installed.some((b) => b.build === catalog.build && b.variant === variant.id);
  const details = (variant: VariantInfo) =>
    [
      formatBytes(variant.sizeBytes, locale),
      t(variant.hasChecksum ? "backends.checksumAvailable" : "backends.checksumMissing"),
      ...(variant.needsVendorRuntime ? [t("backends.needsVendorRuntime")] : []),
    ].join(" · ");

  return (
    <div className="flex flex-col gap-3">
      {recommended && (
        <div className="flex items-center justify-between gap-4 rounded-md border border-sky-900 bg-sky-950/30 px-3 py-2.5">
          <div className="min-w-0">
            <p className="text-sm text-neutral-100">
              {t("backends.recommended", { variant: recommended.id, build: catalog.build })}
            </p>
            <p className="text-xs text-neutral-400">{t(`backends.reasons.${catalog.reason}`)}</p>
            <p className="text-xs text-neutral-500">{details(recommended)}</p>
          </div>
          <Button
            primary
            disabled={installing !== null || isInstalled(recommended)}
            onClick={() => void install(recommended.id)}
          >
            {t(isInstalled(recommended) ? "backends.installed" : "backends.installRecommended")}
          </Button>
        </div>
      )}
      {others.length > 0 && (
        <details>
          <summary className="cursor-pointer text-sm text-neutral-400 hover:text-neutral-200">
            {t("backends.otherVariants")}
          </summary>
          <ul className="mt-2 flex flex-col gap-2">
            {others.map((variant) => (
              <li key={variant.id} className="flex items-center justify-between gap-4 text-sm">
                <div className="min-w-0">
                  <p className="text-neutral-200">{variant.id}</p>
                  <p className="text-xs text-neutral-500">{details(variant)}</p>
                </div>
                <Button disabled={installing !== null || isInstalled(variant)} onClick={() => void install(variant.id)}>
                  {t(isInstalled(variant) ? "backends.installed" : "backends.install")}
                </Button>
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
