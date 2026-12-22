import { Play } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import type { RuntimeErrorInfo } from "../errors";
import { useRuntime } from "../RuntimeProvider";

interface RunPlanButtonProps {
  modelPath: string;
  contextSize: number;
  // False while the shown plan is still being re-evaluated for a new context
  planReady: boolean;
  doesNotFit: boolean;
  onStarted: () => void;
}

export function RunPlanButton({ modelPath, contextSize, planReady, doesNotFit, onStarted }: RunPlanButtonProps) {
  const { t } = useTranslation();
  const { backend, start } = useRuntime();
  const { running } = useBenchmark();
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<RuntimeErrorInfo | null>(null);

  const disabledReason =
    backend.status === "checking"
      ? t("runtime.run.checkingBackend")
      : backend.status === "missing"
        ? t("runtime.run.noBackend")
        : running !== null
          ? t("runtime.run.benchmarkRunning")
          : doesNotFit
            ? t("runtime.run.doesNotFit")
            : null;

  const run = async () => {
    setStarting(true);
    setError(null);
    const result = await start(modelPath, contextSize);
    setStarting(false);
    if (result) setError(result);
    else onStarted();
  };

  return (
    <div className="flex max-w-80 flex-col items-end gap-1.5 text-right">
      <Button
        primary
        large
        onClick={() => void run()}
        disabled={disabledReason !== null || !planReady || starting}
      >
        <Play aria-hidden="true" className="size-3 shrink-0 fill-current" />
        {starting ? t("runtime.run.starting") : t("runtime.run.button")}
      </Button>
      {disabledReason && <p className="text-xs text-muted">{disabledReason}</p>}
      {error && (
        <p role="alert" className="text-xs text-danger">
          {t(`runtime.errors.${error.kind}`)}
        </p>
      )}
    </div>
  );
}
