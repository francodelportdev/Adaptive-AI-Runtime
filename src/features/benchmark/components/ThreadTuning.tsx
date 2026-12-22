import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBenchmark } from "../BenchmarkProvider";
import { BenchmarkStatus } from "./BenchmarkStatus";

interface ThreadTuningProps {
  modelPath: string;
  measured: boolean;
}

export function ThreadTuning({ modelPath, measured }: ThreadTuningProps) {
  const { t } = useTranslation();
  const { backend, modelLoaded } = useRuntime();
  const { running, measureThreads } = useBenchmark();

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-4">
        <p className="text-xs text-muted">
          {modelLoaded
            ? t("benchmark.stopModelFirst")
            : t(measured ? "benchmark.threads.measuredHint" : "benchmark.threads.estimatedHint")}
        </p>
        <Button
          disabled={running !== null || modelLoaded || backend.status !== "found"}
          onClick={() => void measureThreads(modelPath)}
        >
          {t(measured ? "benchmark.threads.measureAgain" : "benchmark.threads.measure")}
        </Button>
      </div>
      <BenchmarkStatus task="threads" />
    </div>
  );
}
