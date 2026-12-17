import { useTranslation } from "react-i18next";
import { PageHeader } from "../components/PageHeader";
import { BackendsSettings } from "../features/backends/components/BackendsSettings";
import { LanguageSelector } from "../features/settings/LanguageSelector";

export function SettingsPage() {
  const { t } = useTranslation();

  return (
    <>
      <PageHeader title={t("nav.settings")} description={t("settings.description")} />
      <div className="flex max-w-2xl flex-col gap-4">
        <section className="rounded-lg border border-neutral-800 bg-neutral-900/50 p-5">
          <LanguageSelector />
        </section>
        <section className="rounded-lg border border-neutral-800 bg-neutral-900/50 p-5">
          <BackendsSettings />
        </section>
      </div>
    </>
  );
}
