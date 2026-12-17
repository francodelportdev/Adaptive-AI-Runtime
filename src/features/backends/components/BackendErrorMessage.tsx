import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import type { BackendErrorInfo } from "../types";

export function BackendErrorMessage({ error }: { error: BackendErrorInfo }) {
  const { t } = useTranslation();
  if (error.kind === "cancelled") {
    return (
      <p role="status" className="text-tight">
        {t("backends.errors.cancelled")}
      </p>
    );
  }
  return <Alert message={t(`backends.errors.${error.kind}`)} detail={error.message} />;
}
