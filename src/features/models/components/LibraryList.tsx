import { useTranslation } from "react-i18next";
import { SectionLabel } from "../../../components/SectionLabel";
import { formatBytes } from "../../../lib/format";
import type { ModelEntry } from "../types";

interface LibraryListProps {
  models: ModelEntry[];
  selectedPath: string | null;
  disabled: boolean;
  onSelect: (model: ModelEntry) => void;
}

export function LibraryList({ models, selectedPath, disabled, onSelect }: LibraryListProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  if (models.length === 0) return null;

  return (
    <>
      <SectionLabel>{t("models.library")}</SectionLabel>
      <ul className="flex flex-col gap-1.5" aria-label={t("models.library")}>
        {models.map((model) => {
          const selected = model.path === selectedPath;
          const details = [
            model.origin?.repo ?? t(`models.source.${model.source}`),
            model.sizeBytes === null ? t("models.missing") : formatBytes(model.sizeBytes, locale),
          ];
          return (
            <li key={model.id}>
              <button
                type="button"
                disabled={disabled}
                aria-current={selected}
                onClick={() => onSelect(model)}
                className={`flex w-full flex-col gap-1 rounded-tile border px-3 py-2 text-left transition-colors disabled:cursor-not-allowed ${
                  selected ? "border-accent bg-active" : "border-border bg-panel hover:bg-active"
                }`}
              >
                <span className="font-mono text-xs font-semibold break-all">{model.id}</span>
                <span className="text-xs break-all text-muted">{details.join(" · ")}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}
