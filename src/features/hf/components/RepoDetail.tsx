import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { formatParameterCount, formatTokensShort } from "../../../lib/format";
import { openHuggingFace } from "../../../lib/openLink";
import { getErrorMessage, invokeCommand } from "../../../lib/tauri";
import type { ModelEntry } from "../../models/types";
import { useDownloads } from "../DownloadsProvider";
import { toHfError } from "../errors";
import type { HfError, QuantPriority, RepoPlans } from "../types";
import { HfErrorAlert } from "./HfErrorAlert";
import { PrioritySelector } from "./PrioritySelector";
import { QuantTable } from "./QuantTable";
import { RecommendationText } from "./RecommendationText";

interface RepoDetailProps {
  repo: string;
  library: ModelEntry[];
}

export function RepoDetail({ repo, library }: RepoDetailProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { active, partials, download, resume } = useDownloads();
  const [plans, setPlans] = useState<RepoPlans | null>(null);
  const [error, setError] = useState<HfError | null>(null);
  const [chosenPriority, setChosenPriority] = useState<QuantPriority | null>(null);
  const [priorityError, setPriorityError] = useState<string | null>(null);

  // Saved right away, so it applies to the next repo and the CLI too
  const choosePriority = (next: QuantPriority) => {
    setChosenPriority(next);
    setPriorityError(null);
    invokeCommand("set_quant_priority", { priority: next }).catch((err: unknown) =>
      setPriorityError(getErrorMessage(err) ?? ""),
    );
  };

  useEffect(() => {
    let current = true;
    setPlans(null);
    setError(null);
    invokeCommand("hf_plans", { repo }).then(
      (result) => current && setPlans(result),
      (err: unknown) => current && setError(toHfError(err)),
    );
    return () => {
      current = false;
    };
  }, [repo]);

  const downloaded = useMemo(
    () => new Set(library.filter((m) => m.origin?.repo === repo).map((m) => m.origin?.quant ?? "")),
    [library, repo],
  );
  const paused = useMemo(
    () => new Set(partials.filter((p) => p.repo === repo).map((p) => p.quant)),
    [partials, repo],
  );

  if (error) return <HfErrorAlert error={error} />;
  if (!plans) {
    return (
      <p role="status" className="text-muted">
        {t("hf.analyzing")}
      </p>
    );
  }

  const compact = new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 1 });
  const details = [
    plans.architecture,
    plans.parameterCount === null ? null : formatParameterCount(plans.parameterCount, locale),
    t("hf.downloads", { value: compact.format(plans.downloads) }),
  ].filter((d) => d !== null);
  const priority = chosenPriority ?? plans.priority;
  const recommendation = plans.recommendations[priority];

  const start = (quant: string) => {
    const partial = partials.find((p) => p.repo === repo && p.quant === quant);
    void (partial ? resume(partial.id) : download(repo, quant));
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <h2 className="font-heading text-[22px] leading-7 font-semibold tracking-tight break-all">{plans.id}</h2>
          <p className="tabular-nums text-xs text-muted">{details.join(" · ")}</p>
          <span className="flex flex-wrap gap-1.5">
            <Badge label={plans.license ?? t("hf.noLicense")} tone={plans.license ? "info" : "neutral"} />
            {plans.gated !== "open" && <Badge label={t(`hf.gate.${plans.gated}`)} tone="tight" />}
          </span>
        </div>
        <Button onClick={() => void openHuggingFace(plans.url)}>{t("hf.openRepo")}</Button>
      </div>

      {plans.accessError && <HfErrorAlert error={plans.accessError} />}
      {plans.incompatible && (
        <Alert message={t("hf.incompatible.title")} detail={t("hf.incompatible.detail")} />
      )}
      {priorityError !== null && <Alert message={t("hf.priority.saveFailed")} detail={priorityError} />}
      {!plans.accessError && !plans.incompatible && plans.quants.length > 0 && (
        <div className="flex flex-col gap-3">
          <PrioritySelector value={priority} onChange={choosePriority} />
          {recommendation ? (
            <RecommendationText recommendation={recommendation} />
          ) : (
            <p className="text-text-soft">
              {plans.smallContextOnly !== null
                ? t("hf.smallContextOnly", { tokens: formatTokensShort(plans.smallContextOnly, locale) })
                : priority === "balanced" && plans.balancedFloor !== null
                  ? t("hf.belowFloor", { floor: t(`hf.quality.${plans.balancedFloor}.label`) })
                  : t("hf.nothingFits")}
            </p>
          )}
          <p className="text-xs text-muted">
            {plans.bandwidth
              ? t("hf.speedSource", {
                  bandwidth: new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(
                    plans.bandwidth.bytesPerSecond / 1e9,
                  ),
                })
              : t("hf.noSpeed")}
          </p>
        </div>
      )}
      {plans.quants.length === 0 ? (
        <p className="text-muted">{t("hf.noQuants")}</p>
      ) : (
        <QuantTable
          quants={plans.quants}
          recommended={recommendation?.quant ?? null}
          downloaded={downloaded}
          paused={paused}
          busy={active !== null}
          bandwidth={plans.bandwidth?.bytesPerSecond ?? null}
          onDownload={start}
        />
      )}
      <p className="text-xs text-muted">{t("hf.headerOnly")}</p>
    </div>
  );
}
