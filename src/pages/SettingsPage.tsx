import { Globe, Info, KeyRound, type LucideIcon, Plug, Server } from "lucide-react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { PageHeader } from "../components/PageHeader";
import { BackendsSettings } from "../features/backends/components/BackendsSettings";
import { HfTokenSettings } from "../features/hf/components/HfTokenSettings";
import { LocalApiSettings } from "../features/localApi/LocalApiSettings";
import { About } from "../features/settings/About";
import { SETTINGS_SECTIONS as SECTIONS, type SettingsSection as Section } from "./types";
import { LanguageSelector } from "../features/settings/LanguageSelector";


const ICONS: Record<Section, LucideIcon> = {
  general: Globe,
  backends: Server,
  localApi: Plug,
  huggingFace: KeyRound,
  about: Info,
};

const CONTENT: Record<Section, ReactNode> = {
  general: <LanguageSelector />,
  backends: <BackendsSettings />,
  localApi: <LocalApiSettings />,
  huggingFace: <HfTokenSettings />,
  about: <About />,
};

export function SettingsPage({ initialSection = "general" }: { initialSection?: Section }) {
  const { t } = useTranslation();
  const [section, setSection] = useState<Section>(initialSection);

  return (
    <>
      <PageHeader title={t("nav.settings")} />
      <div className="flex min-h-0 flex-1">
        <nav
          aria-label={t("settings.sections.label")}
          className="flex w-48 shrink-0 flex-col gap-1 overflow-y-auto border-r border-border px-3 py-5"
        >
          {SECTIONS.map((id) => {
            const Icon = ICONS[id];
            return (
              <button
                key={id}
                type="button"
                aria-current={id === section ? "true" : undefined}
                onClick={() => setSection(id)}
                className={`flex items-center gap-2.5 rounded-control px-2.5 py-2 text-left transition-colors ${
                  id === section ? "bg-active text-text" : "text-muted hover:bg-active/60 hover:text-text"
                }`}
              >
                <Icon aria-hidden="true" className="size-4 shrink-0" />
                {t(`settings.sections.${id}`)}
              </button>
            );
          })}
        </nav>
        {/* The key resets the scroll position between sections */}
        <div key={section} className="min-w-0 flex-1 overflow-y-auto px-7 py-6">
          <div className="flex max-w-3xl flex-col gap-4">{CONTENT[section]}</div>
        </div>
      </div>
    </>
  );
}
