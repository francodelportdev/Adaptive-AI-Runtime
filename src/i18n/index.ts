import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import en from "./locales/en.json";
import es from "./locales/es.json";

export const SUPPORTED_LANGUAGES = ["en", "es"] as const;
export type Language = (typeof SUPPORTED_LANGUAGES)[number];

export const DEFAULT_LANGUAGE: Language = "en";
export const defaultNS = "translation";

// `satisfies` makes a missing key in es.json a type error
export const resources = {
  en: { translation: en },
  es: { translation: es satisfies typeof en },
} as const;

const STORAGE_KEY = "language";

export function isLanguage(value: string | null): value is Language {
  return SUPPORTED_LANGUAGES.some((lang) => lang === value);
}

function getStoredLanguage(): Language {
  const stored = localStorage.getItem(STORAGE_KEY);
  return isLanguage(stored) ? stored : DEFAULT_LANGUAGE;
}

export function changeLanguage(language: Language): Promise<unknown> {
  localStorage.setItem(STORAGE_KEY, language);
  return i18n.changeLanguage(language);
}

void i18n.use(initReactI18next).init({
  resources,
  defaultNS,
  lng: getStoredLanguage(),
  fallbackLng: DEFAULT_LANGUAGE,
  interpolation: { escapeValue: false },
});

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});
document.documentElement.lang = i18n.language;

export default i18n;
