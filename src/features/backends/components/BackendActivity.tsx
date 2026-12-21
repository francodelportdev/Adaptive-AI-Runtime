import { useTranslation } from "react-i18next";
import { useBackends } from "../BackendsProvider";
import { BackendErrorMessage } from "./BackendErrorMessage";
import { InstallProgressBar } from "./InstallProgressBar";

// Progress and failures of any variant, whichever card started them
export function BackendActivity() {
  const { t } = useTranslation();
  const { catalog, catalogError, checking, error } = useBackends();

  return (
    <>
      {checking && !catalog && (
        <p role="status" className="text-muted">
          {t("backends.loading")}
        </p>
      )}
      {catalogError && <BackendErrorMessage error={catalogError} />}
      <InstallProgressBar />
      {error && <BackendErrorMessage error={error} />}
    </>
  );
}
