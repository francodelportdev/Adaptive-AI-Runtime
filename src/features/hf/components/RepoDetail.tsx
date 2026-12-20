import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { formatParameterCount } from "../../../lib/format";
import { openHuggingFace } from "../../../lib/openLink";
import { invokeCommand } from "../../../lib/tauri";
import type { ModelEntry } from "../../models/types";
import { useDownloads } from "../DownloadsProvider";
import { toHfError } from "../errors";
import type { HfError, RepoPlans } from "../types";
import { HfErrorAlert } from "./HfErrorAlert";
import { QuantTable } from "./QuantTable";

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
  const recommended = plans.quants.find((q) => q.quant === plans.recommended);

  const start = (quant: string) => {
    const partial = partials.find((p) => p.repo === repo && p.quant === quant);
    void (partial ? resume(partial.id) : download(repo, quant));
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <h2 className="font-heading text-[22px] leading-7 font-semibold tracking-tight break-all">{plans.id}</h2>
          <p className="font-mono text-xs text-muted">{details.join(" · ")}</p>
          <span className="flex flex-wrap gap-1.5">
            <Badge label={plans.license ?? t("hf.noLicense")} tone={plans.license ? "info" : "neutral"} />
            {plans.gated !== "open" && <Badge label={t(`hf.gate.${plans.gated}`)} tone="tight" />}
          </span>
        </div>
        <Button onClick={() => void openHuggingFace(plans.url)}>{t("hf.openRepo")}</Button>
      </div>

      {plans.accessError && <HfErrorAlert error={plans.accessError} />}
      {!plans.accessError && plans.quants.length > 0 && (
        <div className="flex flex-col gap-1">
          <p className="text-text-soft">
            {recommended && plans.reason
              ? plans.reason.kind === "keepsSpeed"
                ? t("hf.reason.keepsSpeed", {
                    quant: recommended.quant,
                    status: t(`recommendation.status.${plans.reason.status}`),
                    share: plans.reason.speedSharePercent,
                    min: plans.reason.minSpeedSharePercent,
                    fastest: plans.reason.fastest,
                  })
                : t("hf.reason.balanced", {
                    quant: recommended.quant,
                    status: t(`recommendation.status.${plans.reason.status}`),
                    ceiling: plans.reason.ceiling,
                  })
              : t("hf.nothingFits")}
          </p>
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
          recommended={plans.recommended}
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
