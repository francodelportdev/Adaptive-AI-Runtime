import { getVersion } from "@tauri-apps/api/app";
import { ExternalLink } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { InfoList } from "../../components/InfoList";
import { openRepository } from "../../lib/openLink";

export function About() {
  const { t } = useTranslation();
  const [version, setVersion] = useState("—");

  useEffect(() => {
    getVersion().then(setVersion, () => undefined);
  }, []);

  return (
    <>
      <Card title={t("settings.about.title")}>
        <div className="flex flex-col gap-1">
          <p className="font-heading text-[22px] leading-7 font-semibold">{t("app.name")}</p>
          <p className="text-text-soft">{t("settings.about.description")}</p>
        </div>
        <InfoList
          items={[
            { label: t("settings.about.version"), value: version },
            { label: t("settings.about.license"), value: t("settings.about.licenseName") },
          ]}
        />
        <div className="flex">
          <Button onClick={() => void openRepository()}>
            <ExternalLink aria-hidden="true" className="size-3.5 shrink-0" />
            {t("settings.about.repository")}
          </Button>
        </div>
      </Card>
      <Card title={t("settings.about.support")}>
        <p className="text-text-soft">{t("settings.about.supportHint")}</p>
        {/* Placeholder until there is a donations page */}
        <div className="flex">
          <Button disabled>{t("settings.about.donateSoon")}</Button>
        </div>
      </Card>
    </>
  );
}
