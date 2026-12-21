import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { formatBytes, formatSpeed } from "../../../lib/format";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import { BenchmarkStatus } from "../../benchmark/components/BenchmarkStatus";
import { useRuntime } from "../../runtime/RuntimeProvider";
import type { Plan } from "../types";
import { UsabilityLabel } from "./UsabilityLabel";

const TIER_COLORS = { vram: "bg-accent", ram: "bg-weights", disk: "bg-tight" } as const;

// Where the weights live, and the speed expected from it
export function PlanTiers({ plan, modelPath }: { plan: Plan; modelPath: string }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { modelLoaded } = useRuntime();
  const { running, measureDisk } = useBenchmark();
  const { tiers } = plan;
  const bytes = (value: number) => formatBytes(value, locale);

  // Without a plan that runs, the weights have no place to be shown in
  if (plan.status === "exceedsRam" || plan.status === "doesNotFit") return null;

  const shown = (["vram", "ram", "disk"] as const).flatMap((id) => {
    const tier = tiers[id];
    return tier && tier.weightsBytes > 0 ? [{ id, tier }] : [];
  });
  const total = shown.reduce((sum, { tier }) => sum + tier.weightsBytes, 0);

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
        <span className="font-semibold">{t("recommendation.tiers.title")}</span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          {plan.estimatedTokensPerSecond === null
            ? t("recommendation.tiers.noEstimate")
            : t("recommendation.tiers.estimate", { speed: formatSpeed(plan.estimatedTokensPerSecond, locale) })}
          {plan.usability && <UsabilityLabel usability={plan.usability} />}
        </span>
      </div>
      <div aria-hidden="true" className="flex h-3 overflow-hidden rounded-full bg-track">
        {shown.map(({ id, tier }) => (
          <div key={id} className={TIER_COLORS[id]} style={{ width: `${(tier.weightsBytes / total) * 100}%` }} />
        ))}
      </div>
      <ul className="flex flex-wrap gap-x-4.5 gap-y-1 text-xs text-text-soft">
        {shown.map(({ id, tier }) => (
          <li key={id} className="flex items-center gap-1.5">
            <span aria-hidden="true" className={`size-2 rounded-xs ${TIER_COLORS[id]}`} />
            {id === "disk" ? t(`recommendation.disks.${tiers.diskType}`) : t(`recommendation.memory.${id}`)}{" "}
            {bytes(tier.weightsBytes)}
            <span className="text-muted">
              {t("recommendation.tiers.perToken", { value: bytes(tier.bytesPerToken) })}
            </span>
          </li>
        ))}
      </ul>
      {tiers.disk && (
        <>
          <div className="flex items-center justify-between gap-4">
            <p className="text-xs text-muted">
              {modelLoaded
                ? t("benchmark.stopModelFirst")
                : t(tiers.disk.bytesPerSecond === null ? "benchmark.disk.unmeasuredHint" : "benchmark.disk.measuredHint")}
            </p>
            <Button disabled={running !== null || modelLoaded} onClick={() => void measureDisk(modelPath)}>
              {t(tiers.disk.bytesPerSecond === null ? "benchmark.disk.measure" : "benchmark.disk.measureAgain")}
            </Button>
          </div>
          <BenchmarkStatus task="disk" />
        </>
      )}
    </div>
  );
}
