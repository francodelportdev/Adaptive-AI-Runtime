import { useRuntime } from "../runtime/RuntimeProvider";
import { useBackends } from "./BackendsProvider";
import type { InstalledBackend } from "./types";

// The managed backend that runs models now, when it is the variant recommended for this machine
export function useRecommendedInUse(): InstalledBackend | null {
  const { backend } = useRuntime();
  const { catalog, registry } = useBackends();
  if (backend.status !== "found" || backend.info.source !== "managed") return null;
  const active = registry.installed.find((b) => b.id === registry.active);
  return active && active.variant === catalog?.recommended ? active : null;
}
