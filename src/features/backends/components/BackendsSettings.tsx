import { useEffect } from "react";
import { BackendComparisonCard } from "../../benchmark/components/BackendComparisonCard";
import { useBackends } from "../BackendsProvider";
import { BackendActivity } from "./BackendActivity";
import { CurrentBackend } from "./CurrentBackend";
import { CustomPathNotice } from "./CustomPathNotice";
import { CustomServerSettings } from "./CustomServerSettings";
import { InstalledBackends } from "./InstalledBackends";
import { OtherVariants } from "./OtherVariants";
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
      <BackendActivity />
      <BackendComparisonCard />
      <InstalledBackends />
      <OtherVariants />
      <CustomServerSettings />
    </>
  );
}
