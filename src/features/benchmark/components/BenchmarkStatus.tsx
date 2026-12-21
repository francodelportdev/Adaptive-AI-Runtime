import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { UsageBar } from "../../../components/UsageBar";
import { type BenchmarkTask, useBenchmark } from "../BenchmarkProvider";

// Progress of a running benchmark, or why the last one of this kind failed
export function BenchmarkStatus({ task }: { task: BenchmarkTask }) {
  const { t } = useTranslation();
  const { running, progress, failure, cancel } = useBenchmark();

  if (running === task) {
    const label = progress
      ? t("benchmark.progress", { run: progress.completed + 1, total: progress.total })
      : t("benchmark.starting");
    return (
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <UsageBar
            role="progressbar"
            className="bg-accent"
            label={label}
            used={progress?.completed ?? 0}
            total={progress?.total ?? 0}
          />
          <p className="mt-1.5 tabular-nums text-xs text-muted">{label}</p>
        </div>
        <Button onClick={cancel}>{t("benchmark.cancel")}</Button>
      </div>
    );
  }
  if (failure?.task !== task) return null;
  if (failure.error.kind === "cancelled") {
    return (
      <p role="status" className="text-tight">
        {t("benchmark.errors.cancelled")}
      </p>
    );
  }
  return <Alert message={t(`benchmark.errors.${failure.error.kind}`)} detail={failure.error.message} />;
}
