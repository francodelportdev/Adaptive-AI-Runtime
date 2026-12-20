import type { TOptions } from "i18next";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { ContextSlider } from "../../../components/ContextSlider";
import { SectionLabel } from "../../../components/SectionLabel";
import { StatTile } from "../../../components/StatTile";
import { StatusPill } from "../../../components/StatusPill";
import { contextSteps } from "../../../lib/context";
import { formatBytes, formatSpeed, formatTokensShort } from "../../../lib/format";
import { CustomPathNotice } from "../../backends/components/CustomPathNotice";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import { ThreadTuning } from "../../benchmark/components/ThreadTuning";
import type { ModelInfo } from "../../models/types";
import { RunPlanButton } from "../../runtime/components/RunPlanButton";
import { PLAN_STATUS_TONES } from "../statusTones";
import type { Plan, Reason, ReasonParam } from "../types";
import type { RecommendationState } from "../useRecommendation";
import { PlanMemory } from "./PlanMemory";

interface PlanPanelProps {
  model: ModelInfo;
  recommendation: RecommendationState;
  onRunStarted: () => void;
}

export function PlanPanel({ model, recommendation, onRunStarted }: PlanPanelProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { plan, error } = recommendation;
  const number = (n: number) => new Intl.NumberFormat(locale).format(n);

  const details = [
    model.architecture,
    model.blockCount === null ? null : t("models.layers", { count: model.blockCount }),
    model.contextLength === null ? null : t("models.contextMax", { value: number(model.contextLength) }),
  ].filter((detail) => detail !== null);

  return (
    <section
      aria-label={t("recommendation.title")}
      className="flex min-h-full min-w-0 flex-1 flex-col gap-4.5 rounded-card border border-border bg-panel px-6 py-5.5"
    >
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <h2 className="font-heading text-[22px] leading-7 font-semibold tracking-tight break-words">
            {model.name ?? t("models.unknown")}
          </h2>
          <p className="font-mono text-xs text-muted">{details.join(" · ")}</p>
          <p className="truncate font-mono text-xs text-muted" title={model.filePath}>
            {model.filePath}
          </p>
        </div>
        {plan && (
          <div className="flex shrink-0 flex-col items-end gap-1.5">
            <StatusPill
              tone={PLAN_STATUS_TONES[plan.status]}
              label={t(`recommendation.status.${plan.status}`)}
            />
            {plan.requiresClosingApps && (
              <span className="text-xs text-tight">{t("recommendation.requiresClosingApps")}</span>
            )}
          </div>
        )}
      </div>

      {error && <Alert message={t(`recommendation.errors.${error.kind}`)} detail={error.message} />}
      {!plan && !error && <p className="text-muted">{t("recommendation.loading")}</p>}
      {plan && (
        <PlanDetails
          plan={plan}
          modelPath={model.filePath}
          recommendation={recommendation}
          onRunStarted={onRunStarted}
        />
      )}
    </section>
  );
}

interface PlanDetailsProps {
  plan: Plan;
  modelPath: string;
  recommendation: RecommendationState;
  onRunStarted: () => void;
}

function PlanDetails({ plan, modelPath, recommendation, onRunStarted }: PlanDetailsProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { recommended, loading, evaluate, refresh } = recommendation;
  const [context, setContext] = useState<number | null>(null);
  const suggestedVariant = plan.reasons.find((r) => r.key === "backendWithoutGpu")?.params.variant;
  const selected = context ?? plan.contextSize;
  const max = plan.maxContextSize;

  const number = (n: number) => new Intl.NumberFormat(locale).format(n);
  const paramText = (param: ReasonParam) => {
    if (param.type === "bytes") return formatBytes(param.value, locale);
    if (param.type === "speed") return formatSpeed(param.value, locale);
    return param.type === "count" ? number(param.value) : param.value;
  };
  const reasonText = (reason: Reason) => {
    const params: TOptions = Object.fromEntries(
      Object.entries(reason.params).map(([name, param]) => [name, paramText(param)]),
    );
    return t(`recommendation.reasons.${reason.key}`, params);
  };

  // Also covers a measurement that was started before this plan was opened
  const { measurements } = useBenchmark();
  const seenMeasurements = useRef(measurements);
  useEffect(() => {
    if (seenMeasurements.current === measurements) return;
    seenMeasurements.current = measurements;
    if (context === null) refresh();
    else evaluate(context);
  }, [measurements, context, refresh, evaluate]);

  const selectContext = (value: number) => {
    setContext(value);
    evaluate(value);
  };

  const kvBytes = plan.memory.ram.kvBytes + (plan.memory.vram?.kvBytes ?? 0);
  // Back to the recommended size when above it, otherwise one step down
  const suggestedContext =
    !recommended || max === null || plan.status === "comfortable"
      ? undefined
      : selected > recommended.contextSize
        ? recommended.contextSize
        : contextSteps(max, recommended.contextSize)
            .filter((size) => size < selected)
            .pop();

  return (
    <>
      <div className={`flex flex-col gap-4.5 transition-opacity ${loading ? "opacity-60" : ""}`}>
        <dl className="grid grid-cols-4 gap-2.5">
          <StatTile
            label={t("recommendation.deviceMode")}
            value={t(`recommendation.devices.${plan.deviceMode}`)}
            text
          />
          <StatTile
            label={t("recommendation.tiles.gpuLayers")}
            value={number(plan.gpuLayers)}
            suffix={`/${number(plan.totalLayers)}`}
          />
          <StatTile label={t("recommendation.tiles.context")} value={number(plan.contextSize)} />
          <StatTile
            label={t("recommendation.tiles.threads")}
            value={plan.threads === null ? t("models.unknown") : number(plan.threads)}
            suffix={
              plan.threads === null
                ? undefined
                : ` (${t(plan.threadsMeasured ? "benchmark.threads.measured" : "benchmark.threads.estimated")})`
            }
            text={plan.threads === null}
          />
        </dl>
        {plan.estimatedTokensPerSecond !== null && (
          <p className="text-xs text-muted">
            {t("recommendation.estimatedSpeed", {
              speed: formatSpeed(plan.estimatedTokensPerSecond, locale),
              bytes: formatBytes(plan.bytesPerToken, locale),
            })}
          </p>
        )}
        <ThreadTuning
          modelPath={modelPath}
          measured={plan.threadsMeasured}
        />

        <PlanMemory plan={plan} />

        {recommended && max !== null && (
          <ContextSlider
            value={selected}
            recommended={recommended.contextSize}
            max={max}
            hint={t("recommendation.context.kvPerToken", {
              value: formatBytes(kvBytes / plan.contextSize, locale),
            })}
            onChange={selectContext}
          />
        )}

        {suggestedVariant?.type === "text" && (
          <CustomPathNotice
            suggestedVariant={suggestedVariant.value}
            onCleared={() => {
              setContext(null);
              refresh();
            }}
          />
        )}

        <div className="flex flex-col gap-2 border-t border-border pt-3.5">
          <SectionLabel>{t("recommendation.why")}</SectionLabel>
          <ul className="grid grid-cols-2 gap-x-5 gap-y-2 text-text-soft">
            {plan.reasons.map((reason) => (
              <li key={reason.key}>{reasonText(reason)}</li>
            ))}
          </ul>
        </div>
      </div>

      <div className="mt-auto flex items-center justify-between gap-4">
        <p className="text-xs text-muted">{t("recommendation.speedNote")}</p>
        <div className="flex shrink-0 items-start gap-2.5">
          {suggestedContext !== undefined && (
            <Button large onClick={() => selectContext(suggestedContext)}>
              {t("recommendation.context.use", { value: formatTokensShort(suggestedContext, locale) })}
            </Button>
          )}
          <RunPlanButton
            modelPath={modelPath}
            contextSize={selected}
            planReady={!loading && plan.contextSize === selected}
            doesNotFit={plan.status === "doesNotFit"}
            onStarted={onRunStarted}
          />
        </div>
      </div>
    </>
  );
}
