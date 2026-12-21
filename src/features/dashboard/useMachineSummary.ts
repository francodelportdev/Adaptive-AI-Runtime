import { useEffect, useState } from "react";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import { useBackends } from "../backends/BackendsProvider";
import { useBenchmark } from "../benchmark/BenchmarkProvider";
import { useDownloads } from "../hf/DownloadsProvider";
import type { MachineSummary } from "./types";

// Asked again after measurements, backend switches and downloads, which change the limits or free space
export function useMachineSummary() {
  const { measurements } = useBenchmark();
  const { registry } = useBackends();
  const { libraryVersion } = useDownloads();
  const [summary, setSummary] = useState<MachineSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    invokeCommand("get_machine_summary").then(
      (next) => current && (setSummary(next), setError(null)),
      (err: unknown) => current && setError(getErrorMessage(err) ?? ""),
    );
    return () => {
      current = false;
    };
  }, [measurements, registry.active, libraryVersion]);

  return { summary, error };
}
