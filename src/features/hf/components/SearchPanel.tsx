import { type FormEvent, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { SectionLabel } from "../../../components/SectionLabel";
import { invokeCommand } from "../../../lib/tauri";
import { toHfError } from "../errors";
import type { HfError, RepoSummary } from "../types";
import { HfErrorAlert } from "./HfErrorAlert";

interface SearchPanelProps {
  selected: string | null;
  onSelect: (repo: string) => void;
}

export function SearchPanel({ selected, onSelect }: SearchPanelProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const inputId = useId();
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<RepoSummary[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<HfError | null>(null);

  const search = async (event: FormEvent) => {
    event.preventDefault();
    setSearching(true);
    setError(null);
    try {
      setResults(await invokeCommand("hf_search", { query }));
    } catch (err: unknown) {
      setError(toHfError(err));
    } finally {
      setSearching(false);
    }
  };

  const compact = new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 1 });

  return (
    <section aria-label={t("hf.search.title")} className="flex w-72 shrink-0 flex-col gap-2.5 xl:w-80">
      <SectionLabel>{t("hf.search.title")}</SectionLabel>
      <form onSubmit={(e) => void search(e)} className="flex gap-2">
        <label htmlFor={inputId} className="sr-only">
          {t("hf.search.label")}
        </label>
        <input
          id={inputId}
          type="search"
          value={query}
          spellCheck={false}
          placeholder={t("hf.search.placeholder")}
          onChange={(e) => setQuery(e.currentTarget.value)}
          className="min-w-0 flex-1 rounded-control border border-border-strong bg-panel-2 px-3 py-1.5 text-ui"
        />
        <Button primary type="submit" disabled={searching}>
          {t("hf.search.submit")}
        </Button>
      </form>
      <p className="text-xs text-muted">{t("hf.search.hint")}</p>
      {error && <HfErrorAlert error={error} />}
      {searching && <p role="status" className="text-muted">{t("hf.search.searching")}</p>}
      {results && !searching && results.length === 0 && <p className="text-muted">{t("hf.search.none")}</p>}
      {results && results.length > 0 && (
        <ul className="flex flex-col gap-2 overflow-y-auto" aria-label={t("hf.search.results")}>
          {results.map((repo) => (
            <li key={repo.id}>
              <button
                type="button"
                aria-current={repo.id === selected}
                onClick={() => onSelect(repo.id)}
                className={`flex w-full flex-col gap-2 rounded-tile border p-3 text-left transition-colors ${
                  repo.id === selected ? "border-accent bg-active" : "border-border bg-panel hover:bg-active"
                }`}
              >
                <span className="text-sm font-semibold break-all">{repo.id}</span>
                <span className="flex flex-wrap items-center gap-1.5">
                  <Badge label={t("hf.downloads", { value: compact.format(repo.downloads) })} />
                  <Badge label={repo.license ?? t("hf.noLicense")} tone={repo.license ? "info" : "neutral"} />
                  {repo.gated !== "open" && <Badge label={t(`hf.gate.${repo.gated}`)} tone="tight" />}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
