import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { formatBytes } from "../../../lib/format";
import { pickModelFile } from "../../../lib/pickModelFile";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";
import type { InstalledBackend } from "../types";
import { variantLabel } from "../variantLabel";

export function OtherVariants() {
  const { t, i18n } = useTranslation();
  const { catalog, registry, installing, install } = useBackends();
  const { backend, modelLoaded } = useRuntime();
  const { running, compareBackend } = useBenchmark();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const others = catalog?.variants.filter((v) => v.id !== catalog.recommended) ?? [];
  if (!catalog || others.length === 0) return null;

  const find = (installed: InstalledBackend[], variant: string) =>
    installed.find((b) => b.build === catalog.build && b.variant === variant);

  // Installs without switching: the user decides once both speeds are known
  const benchmark = async (variant: string) => {
    const modelPath = await pickModelFile();
    if (modelPath === null) return;
    const updated = find(registry.installed, variant) ? registry : await install(variant, false);
    const installed = updated && find(updated.installed, variant);
    if (installed) await compareBackend(installed.id, modelPath);
  };

  // Without a working backend there is nothing to compare with
  const canCompare = backend.status === "found";

  return (
    <Card title={t("backends.otherVariants")}>
      {canCompare && (
        <p className="text-xs text-muted">
          {t(modelLoaded ? "benchmark.stopModelFirst" : "benchmark.backends.hint")}
        </p>
      )}
      <ul className="flex flex-col gap-2.5">
        {others.map((variant) => {
          const installed = find(registry.installed, variant.id);
          const active = installed !== undefined && installed.id === registry.active;
          return (
            <li key={variant.id} className="flex flex-col gap-1.5 rounded-tile bg-panel-2 p-3">
              <p className="font-medium">{variantLabel(variant.id)}</p>
              <p className="text-xs text-muted">
                {formatBytes(variant.sizeBytes, locale)} ·{" "}
                {t(variant.hasChecksum ? "backends.checksumAvailable" : "backends.checksumMissing")}
              </p>
              {variant.needsVendorRuntime && (
                <p className="text-xs text-muted">{t("backends.needsVendorRuntime")}</p>
              )}
              <div className="mt-1 flex">
                {canCompare && !active ? (
                  <Button
                    disabled={installing !== null || running !== null || modelLoaded}
                    onClick={() => void benchmark(variant.id)}
                  >
                    {t(installed ? "benchmark.backends.benchmark" : "benchmark.backends.installAndBenchmark")}
                  </Button>
                ) : (
                  <Button
                    disabled={installing !== null || installed !== undefined}
                    onClick={() => void install(variant.id, true)}
                  >
                    {t(installed ? "backends.installed" : "backends.install")}
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
