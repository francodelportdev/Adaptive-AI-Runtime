import { useTranslation } from "react-i18next";

export function SectionErrorMessage({ message }: { message: string }) {
  const { t } = useTranslation();
  return <p className="text-danger">{t("hardware.sectionError", { message })}</p>;
}
