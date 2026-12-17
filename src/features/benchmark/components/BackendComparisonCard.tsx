import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { StatTile } from "../../../components/StatTile";
import { formatSpeed } from "../../../lib/format";
import { useBackends } from "../../backends/BackendsProvider";
import { variantLabel } from "../../backends/variantLabel";
import { useBenchmark } from "../BenchmarkProvider";
import type { BackendBenchmark } from "../types";
import { BenchmarkStatus } from "./BenchmarkStatus";

export function BackendComparisonCard() {
  const { t, i18n } = useTranslation();
  const { running, failure, comparison } = useBenchmark();
  const { registry, installing, setActive } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (running !== "backends" && failure?.task !== "backends" && !comparison) return null;

  const name = ({ variant }: BackendBenchmark) =>
    variant === null ? t("benchmark.backends.unmanaged") : variantLabel(variant);
  const candidate = comparison?.candidate;
  const canSwitch =
    comparison?.verdict === "candidateFaster" &&
    candidate?.id !== registry.active &&
    registry.installed.some((b) => b.id === candidate?.id);

  return (
    <Card title={t("benchmark.backends.title")}>
      <BenchmarkStatus task="backends" />
      {comparison && (
        <>
          {[comparison.active, comparison.candidate].map((backend, index) => (
            <div key={backend.id ?? "unmanaged"} className="flex flex-col gap-2">
              <p className="flex items-baseline gap-2">
                <span className="font-medium">{name(backend)}</span>
                <span className="text-xs text-muted">
                  {t(index === 0 ? "benchmark.backends.inUse" : "benchmark.backends.tested")}
                </span>
              </p>
              <dl className="grid grid-cols-3 gap-2.5">
                <StatTile
                  label={t("benchmark.generation")}
                  value={formatSpeed(backend.result.generationTokensPerSecond, locale)}
                  suffix={` ${t("benchmark.unit")}`}
                />
                <StatTile
                  label={t("benchmark.prompt")}
                  value={formatSpeed(backend.result.promptTokensPerSecond, locale)}
                  suffix={` ${t("benchmark.unit")}`}
                />
                <StatTile label={t("recommendation.tiles.gpuLayers")} value={backend.result.gpuLayers} />
              </dl>
            </div>
          ))}
          <div className="flex items-center justify-between gap-4">
            <p className="text-text-soft">
              {t(`benchmark.backends.verdict.${comparison.verdict}`, {
                active: name(comparison.active),
                candidate: name(comparison.candidate),
              })}
            </p>
            {canSwitch && candidate && (
              <Button
                primary
                disabled={installing !== null}
                onClick={() => candidate.id !== null && void setActive(candidate.id)}
              >
                {t("benchmark.backends.use", { variant: name(candidate) })}
              </Button>
            )}
          </div>
        </>
      )}
    </Card>
  );
}
