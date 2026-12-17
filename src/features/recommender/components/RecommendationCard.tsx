import type { TOptions } from "i18next";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import { InfoList } from "../../../components/InfoList";
import { formatBytes } from "../../../lib/format";
import { CustomPathNotice } from "../../backends/components/CustomPathNotice";
import type { PlanStatus, Reason, ReasonParam } from "../types";
import { RunPlanButton } from "../../runtime/components/RunPlanButton";
import { useRecommendation } from "../useRecommendation";
import { ContextSlider } from "./ContextSlider";
import { MemoryBar } from "./MemoryBar";

const STATUS_STYLES: Record<PlanStatus, string> = {
  comfortable: "border-emerald-800 bg-emerald-950/50 text-emerald-300",
  tight: "border-amber-800 bg-amber-950/50 text-amber-300",
  exceedsRam: "border-orange-800 bg-orange-950/50 text-orange-300",
  doesNotFit: "border-red-900 bg-red-950/50 text-red-300",
};

interface RecommendationCardProps {
  modelPath: string;
  onRunStarted: () => void;
}

export function RecommendationCard({ modelPath, onRunStarted }: RecommendationCardProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { recommended, plan, loading, error, evaluate, refresh } = useRecommendation(modelPath);
  const [context, setContext] = useState<number | null>(null);

  const number = (n: number) => new Intl.NumberFormat(locale).format(n);
  const paramText = (param: ReasonParam) => {
    if (param.type === "bytes") return formatBytes(param.value, locale);
    return param.type === "count" ? number(param.value) : param.value;
  };
  const reasonText = (reason: Reason) => {
    const params: TOptions = Object.fromEntries(
      Object.entries(reason.params).map(([name, param]) => [name, paramText(param)]),
    );
    return t(`recommendation.reasons.${reason.key}`, params);
  };

  if (!plan) {
    return (
      <Card title={t("recommendation.title")}>
        {error ? (
          <p role="alert" className="text-sm text-red-400">
            {t(`recommendation.errors.${error.kind}`)}
            {error.message && <span className="mt-1 block font-mono text-xs">{error.message}</span>}
          </p>
        ) : (
          <p className="text-sm text-neutral-400">{t("recommendation.loading")}</p>
        )}
      </Card>
    );
  }

  const suggestedVariant = plan.reasons.find((r) => r.key === "backendWithoutGpu")?.params.variant;
  const selected = context ?? plan.contextSize;
  const { ram, vram } = plan.memory;
  const bytes = (value: number) => formatBytes(value, locale);
  const ramUsed = ram.weightsBytes + ram.kvBytes + ram.overheadBytes;
  // Plans beyond the current budget are judged against the "close other apps" budget
  const usesClosedBudget =
    plan.requiresClosingApps || plan.status === "exceedsRam" || plan.status === "doesNotFit";
  const ramBudget = usesClosedBudget ? ram.budgetIfClosedBytes : ram.budgetBytes;

  return (
    <Card title={t("recommendation.title")}>
      <div className={`flex flex-col gap-6 transition-opacity ${loading ? "opacity-60" : ""}`}>
        <div className="flex flex-wrap items-center gap-3">
          <span className={`rounded-md border px-2.5 py-1 text-sm font-medium ${STATUS_STYLES[plan.status]}`}>
            {t(`recommendation.status.${plan.status}`)}
          </span>
          {plan.requiresClosingApps && (
            <span className="text-xs text-amber-400">{t("recommendation.requiresClosingApps")}</span>
          )}
        </div>

        <InfoList
          items={[
            { label: t("recommendation.deviceMode"), value: t(`recommendation.devices.${plan.deviceMode}`) },
            {
              label: t("recommendation.gpuLayers"),
              value: `${number(plan.gpuLayers)}/${number(plan.totalLayers)}`,
            },
            {
              label: t("recommendation.contextSize"),
              value: t("recommendation.context.tokens", { value: number(plan.contextSize) }),
            },
            {
              label: t("recommendation.threads"),
              value: plan.threads === null ? t("models.unknown") : number(plan.threads),
            },
          ]}
        />

        <div className="flex flex-col gap-4">
          <MemoryBar
            title={t("recommendation.memory.ram")}
            caption={t(
              usesClosedBudget
                ? "recommendation.memory.usedOfBudgetClosingApps"
                : "recommendation.memory.usedOfBudget",
              { used: bytes(ramUsed), budget: bytes(ramBudget) },
            )}
            marker={
              usesClosedBudget
                ? {
                    bytes: ram.budgetBytes,
                    label: t("recommendation.memory.availableNow", { value: bytes(ram.budgetBytes) }),
                  }
                : undefined
            }
            budgetBytes={ramBudget}
            weightsBytes={ram.weightsBytes}
            kvBytes={ram.kvBytes}
            overheadBytes={ram.overheadBytes}
          />
          {vram && (
            <MemoryBar
              title={t("recommendation.memory.vram")}
              caption={t("recommendation.memory.usedOfBudget", {
                used: bytes(vram.weightsBytes + vram.kvBytes + vram.overheadBytes),
                budget: bytes(vram.budgetBytes),
              })}
              budgetBytes={vram.budgetBytes}
              weightsBytes={vram.weightsBytes}
              kvBytes={vram.kvBytes}
              overheadBytes={vram.overheadBytes}
            />
          )}
        </div>

        {recommended && plan.maxContextSize !== null && (
          <ContextSlider
            value={selected}
            recommended={recommended.contextSize}
            max={plan.maxContextSize}
            onChange={(value) => {
              setContext(value);
              evaluate(value);
            }}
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

        {error && (
          <p role="alert" className="text-sm text-red-400">
            {t(`recommendation.errors.${error.kind}`)}
          </p>
        )}

        <RunPlanButton
          modelPath={modelPath}
          contextSize={selected}
          planReady={!loading && plan.contextSize === selected}
          doesNotFit={plan.status === "doesNotFit"}
          onStarted={onRunStarted}
        />

        <div>
          <h3 className="mb-2 text-sm text-neutral-500">{t("recommendation.why")}</h3>
          <ul className="flex list-disc flex-col gap-1.5 pl-5 text-sm text-neutral-300 marker:text-neutral-600">
            {plan.reasons.map((reason) => (
              <li key={reason.key}>{reasonText(reason)}</li>
            ))}
          </ul>
        </div>
      </div>
    </Card>
  );
}
