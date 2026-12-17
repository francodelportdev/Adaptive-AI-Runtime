import { useTranslation } from "react-i18next";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { BackendsSettings } from "../features/backends/components/BackendsSettings";
import { LanguageSelector } from "../features/settings/LanguageSelector";

export function SettingsPage() {
  const { t } = useTranslation();

  return (
    <>
      <PageHeader title={t("nav.settings")} />
      <PageBody>
        <div className="grid grid-cols-3 items-start gap-5">
          <div className="col-span-2 min-w-0">
            <BackendsSettings />
          </div>
          <LanguageSelector />
        </div>
      </PageBody>
    </>
  );
}
