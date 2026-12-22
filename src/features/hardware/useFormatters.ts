import { useTranslation } from "react-i18next";
import { formatBytes, formatPercent } from "../../lib/format";

export function useFormatters() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const unknown = t("hardware.unknown");

  return {
    bytes: (value: number | null) => (value === null ? unknown : formatBytes(value, locale)),
    percent: (part: number, total: number) => formatPercent(part, total, locale),
    text: (value: string | number | null) => (value === null || value === "" ? unknown : String(value)),
    gigahertz: (mhz: number) =>
      new Intl.NumberFormat(locale, { maximumFractionDigits: 2 }).format(mhz / 1000),
    time: (date: Date) => new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(date),
  };
}
