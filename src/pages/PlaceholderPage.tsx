import { useTranslation } from "react-i18next";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";

interface PlaceholderPageProps {
  page: "dashboard";
}

export function PlaceholderPage({ page }: PlaceholderPageProps) {
  const { t } = useTranslation();

  return (
    <>
      <PageHeader title={t(`nav.${page}`)} />
      <PageBody>
        <p>{t(`pages.${page}.description`)}</p>
        <p className="text-muted">{t("pages.comingSoon")}</p>
      </PageBody>
    </>
  );
}
