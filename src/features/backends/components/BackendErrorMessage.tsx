import { useTranslation } from "react-i18next";
import type { BackendErrorInfo } from "../types";

export function BackendErrorMessage({ error }: { error: BackendErrorInfo }) {
  const { t } = useTranslation();
  if (error.kind === "cancelled") {
    return <p className="text-xs text-amber-400">{t("backends.errors.cancelled")}</p>;
  }
  return (
    <div role="alert" className="text-xs text-red-400">
      <p>{t(`backends.errors.${error.kind}`)}</p>
      {error.message && <p className="mt-0.5 font-mono break-words">{error.message}</p>}
    </div>
  );
}
