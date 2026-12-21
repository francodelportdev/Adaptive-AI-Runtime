import { Download } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { formatBytes, formatParameterCount, formatSpeed } from "../../../lib/format";
import { invokeCommand } from "../../../lib/tauri";
import type { NavTarget } from "../../../pages/types";
import { useBackends } from "../../backends/BackendsProvider";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import { useDownloads } from "../../hf/DownloadsProvider";
import { toHfError } from "../../hf/errors";
import { HfErrorAlert } from "../../hf/components/HfErrorAlert";
import type { CuratedPick, HfError } from "../../hf/types";
import type { ModelEntry } from "../../models/types";
import { UsabilityLabel } from "../../recommender/components/UsabilityLabel";
import { PLAN_STATUS_TONES } from "../../recommender/statusTones";

interface RecommendedModelsProps {
  library: ModelEntry[];
  onNavigate: (target: NavTarget) => void;
}

export function RecommendedModels({ library, onNavigate }: RecommendedModelsProps) {
  const { t } = useTranslation();
  const { measurements } = useBenchmark();
  const { registry } = useBackends();
  const [picks, setPicks] = useState<CuratedPick[] | null>(null);
  const [error, setError] = useState<HfError | null>(null);

  useEffect(() => {
    let current = true;
    setError(null);
    invokeCommand("hf_curated_picks").then(
      (next) => current && setPicks(next),
      (err: unknown) => current && setError(toHfError(err)),
    );
    return () => {
      current = false;
    };
  }, [measurements, registry.active]);

  return (
    <Card
      title={t("dashboard.recommended.title")}
      aside={
        <button
          type="button"
          onClick={() => onNavigate({ page: "models", tab: "discover" })}
          className="text-xs text-accent hover:underline"
        >
          {t("dashboard.recommended.more")}
        </button>
      }
    >
      <p className="text-xs text-muted">{t("dashboard.recommended.hint")}</p>
      {error && <HfErrorAlert error={error} />}
      {!picks && !error && (
        <p role="status" className="text-muted">
          {t("dashboard.recommended.loading")}
        </p>
      )}
      {picks?.length === 0 && <p className="text-muted">{t("dashboard.recommended.none")}</p>}
      {picks && picks.length > 0 && (
        <ul className="grid gap-3 md:grid-cols-2">
          {picks.map((pick) => (
            <PickItem key={pick.model.repo} pick={pick} library={library} onNavigate={onNavigate} />
          ))}
        </ul>
      )}
    </Card>
  );
}

interface PickItemProps {
  pick: CuratedPick;
  library: ModelEntry[];
  onNavigate: (target: NavTarget) => void;
}

function PickItem({ pick, library, onNavigate }: PickItemProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { active, download } = useDownloads();
  const { model, quick } = pick;
  const plan = quick.plan;
  const quant = quick.quant;
  const downloaded = library.some((m) => m.origin?.repo === model.repo && m.origin.quant === quant);
  const downloading = active?.repo === model.repo && active.quant === quant;
  const name = model.repo.split("/").pop() ?? model.repo;

  return (
    <li className="flex flex-col gap-2.5 rounded-tile border border-border p-4">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="text-xs text-muted">{t(`hf.use.${model.use}`)}</span>
          <button
            type="button"
            onClick={() => onNavigate({ page: "models", repo: model.repo })}
            className="text-left font-semibold break-all hover:underline"
          >
            {name}
          </button>
        </div>
        <Badge
          label={
            model.moe
              ? t("dashboard.recommended.moe", { params: formatParameterCount(model.parameters, locale) })
              : formatParameterCount(model.parameters, locale)
          }
        />
      </div>
      {plan && (
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge
            label={t("hf.fit.status", { quant, status: t(`recommendation.status.${plan.status}`) })}
            tone={PLAN_STATUS_TONES[plan.status]}
          />
          {plan.usability && <UsabilityLabel usability={plan.usability} />}
        </div>
      )}
      <p className="text-xs text-muted">
        {plan?.estimatedTokensPerSecond != null
          ? t("dashboard.recommended.speed", { speed: formatSpeed(plan.estimatedTokensPerSecond, locale) })
          : t("dashboard.recommended.noSpeed")}
        {quick.sizeBytes !== null && ` · ${formatBytes(quick.sizeBytes, locale)}`}
      </p>
      <div className="mt-auto">
        {downloaded ? (
          <Badge label={t("dashboard.recommended.downloaded")} tone="accent" />
        ) : (
          <Button
            disabled={quant === null || active !== null}
            onClick={() => quant && void download(model.repo, quant)}
          >
            <Download aria-hidden="true" className="size-4" />
            {downloading ? t("dashboard.recommended.downloading") : t("dashboard.recommended.download", { quant })}
          </Button>
        )}
      </div>
    </li>
  );
}
