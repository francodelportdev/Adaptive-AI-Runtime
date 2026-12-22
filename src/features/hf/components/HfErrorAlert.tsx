import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { openHuggingFace } from "../../../lib/openLink";
import type { HfError } from "../types";

// Gated repos get a way to accept their license
export function HfErrorAlert({ error }: { error: HfError }) {
  const { t } = useTranslation();
  const message = t(`hf.errors.${error.kind}`, { seconds: error.retryAfterSecs ?? "?" });
  if (error.kind !== "gated" || error.url === null) {
    return <Alert message={message} detail={error.message} />;
  }
  const url = error.url;
  return (
    <div role="alert" className="flex flex-col gap-2.5 rounded-tile border border-tight/30 bg-tight/10 px-4 py-3">
      <p className="font-medium text-tight">{message}</p>
      <p className="text-text-soft">{t("hf.gatedHelp")}</p>
      <div>
        <Button onClick={() => void openHuggingFace(url)}>{t("hf.openLicense")}</Button>
      </div>
    </div>
  );
}
