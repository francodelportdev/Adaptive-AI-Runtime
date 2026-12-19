import { useTranslation } from "react-i18next";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { BackendsSettings } from "../features/backends/components/BackendsSettings";
import { OtherVariants } from "../features/backends/components/OtherVariants";
import { HfTokenSettings } from "../features/hf/components/HfTokenSettings";
import { LocalApiSettings } from "../features/localApi/LocalApiSettings";
import { LanguageSelector } from "../features/settings/LanguageSelector";
import { LlamaServerSettings } from "../features/settings/LlamaServerSettings";

export function SettingsPage() {
  const { t } = useTranslation();

  return (
    <>
      <PageHeader title={t("nav.settings")} />
      <PageBody>
        <div className="grid grid-cols-3 items-start gap-5">
          <div className="col-span-2 flex min-w-0 flex-col gap-4">
            <BackendsSettings />
            <LocalApiSettings />
          </div>
          <div className="flex min-w-0 flex-col gap-4">
            <OtherVariants />
            <HfTokenSettings />
            <LanguageSelector />
            <LlamaServerSettings />
          </div>
        </div>
      </PageBody>
    </>
  );
}
