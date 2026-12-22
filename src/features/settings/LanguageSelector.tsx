import { useTranslation } from "react-i18next";
import { Card } from "../../components/Card";
import { changeLanguage, SUPPORTED_LANGUAGES } from "../../i18n";

export function LanguageSelector() {
  const { t, i18n } = useTranslation();

  return (
    <Card title={t("settings.language.label")}>
      <div
        role="radiogroup"
        aria-label={t("settings.language.label")}
        className="grid grid-cols-2 gap-1.5 rounded-tile bg-sidebar p-1"
      >
        {SUPPORTED_LANGUAGES.map((language) => (
          <label
            key={language}
            className="cursor-pointer rounded-control p-2 text-center text-muted transition-colors hover:text-text has-checked:bg-track has-checked:font-medium has-checked:text-text has-focus-visible:outline-2 has-focus-visible:outline-accent"
          >
            <input
              type="radio"
              name="language"
              value={language}
              checked={i18n.resolvedLanguage === language}
              onChange={() => void changeLanguage(language)}
              className="sr-only"
            />
            {t(`languages.${language}`)}
          </label>
        ))}
      </div>
      <p className="text-xs text-muted">{t("settings.language.hint")}</p>
    </Card>
  );
}
