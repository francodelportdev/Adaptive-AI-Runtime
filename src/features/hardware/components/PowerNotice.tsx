import { useTranslation } from "react-i18next";
import { Notice } from "../../../components/Notice";
import type { PowerInfo } from "../types";

export function PowerNotice({ power }: { power: PowerInfo | null }) {
  const { t } = useTranslation();
  if (!power?.powerSaving) return null;

  return (
    <Notice title={t("hardware.power.title")}>
      <p>{t("hardware.power.explanation", { setting: power.energyPreference })}</p>
      {power.onAc !== null && (
        <p>{t(power.onAc ? "hardware.power.pluggedIn" : "hardware.power.onBattery")}</p>
      )}
    </Notice>
  );
}
