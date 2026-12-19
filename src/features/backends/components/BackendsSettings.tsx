import { useEffect } from "react";
import { BackendComparisonCard } from "../../benchmark/components/BackendComparisonCard";
import { CurrentBackend } from "../../settings/CurrentBackend";
import { useBackends } from "../BackendsProvider";
import { CustomPathNotice } from "./CustomPathNotice";
import { InstalledBackends } from "./InstalledBackends";
import { RecommendedBackend } from "./RecommendedBackend";

export function BackendsSettings() {
  const { loadCatalog } = useBackends();

  useEffect(() => {
    void loadCatalog(false);
  }, [loadCatalog]);

  return (
    <>
      <CurrentBackend />
      <CustomPathNotice />
      <RecommendedBackend />
      <BackendComparisonCard />
      <InstalledBackends />
    </>
  );
}
