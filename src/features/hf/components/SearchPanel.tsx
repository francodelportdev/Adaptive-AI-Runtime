import { ChevronRight, SlidersHorizontal } from "lucide-react";
import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../../../components/Badge";
import { Button } from "../../../components/Button";
import { SectionLabel } from "../../../components/SectionLabel";
import { formatParameterCount } from "../../../lib/format";
import { invokeCommand } from "../../../lib/tauri";
import { toHfError } from "../errors";
import { fits, useQuickPlan, useQuickPlanMap } from "../quickPlans";
import { type CuratedModel, type HfError, type QuickPlan, type RepoSummary, USE_CASES } from "../types";
import { matchesUse } from "../useCase";
import { FitBadge } from "./FitBadge";
import { HfErrorAlert } from "./HfErrorAlert";
import { apiFilters, DEFAULT_FILTERS, type FilterState, SearchFiltersForm, SIZE_BOUNDS } from "./SearchFilters";

interface SearchPanelProps {
  selected: string | null;
  onSelect: (repo: string) => void;
}

interface Candidate {
  id: string;
  parameterCount: number | null;
  moe: boolean | null;
  summary: RepoSummary | null;
}

// Filters the app applies itself; a repo whose plan is still unknown stays visible
function keep(candidate: Candidate, filters: FilterState, plans: ReadonlyMap<string, QuickPlan>): boolean {
  const [min, max] = SIZE_BOUNDS[filters.size];
  const count = candidate.parameterCount;
  if (count !== null && ((min !== null && count < min) || (max !== null && count > max))) return false;
  if (filters.use && !matchesUse(candidate, filters.use)) return false;
  if (filters.architecture !== "any" && candidate.moe !== (filters.architecture === "moe")) return false;
  const plan = plans.get(candidate.id);
  return !(filters.fitsOnly && plan && !fits(plan));
}

export function SearchPanel({ selected, onSelect }: SearchPanelProps) {
  const { t } = useTranslation();
  const inputId = useId();
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<FilterState>(DEFAULT_FILTERS);
  const [results, setResults] = useState<RepoSummary[] | null>(null);
  const [curated, setCurated] = useState<CuratedModel[]>([]);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<HfError | null>(null);
  const request = useRef(0);
  const plans = useQuickPlanMap();
  const filtersId = useId();
  const [filtersOpen, setFiltersOpen] = useState(false);
  const activeFilters = (Object.keys(DEFAULT_FILTERS) as (keyof FilterState)[]).filter(
    (key) => filters[key] !== DEFAULT_FILTERS[key],
  ).length;

  useEffect(() => {
    invokeCommand("hf_curated").then(setCurated, () => setCurated([]));
  }, []);

  const runSearch = async (text: string, state: FilterState) => {
    const id = ++request.current;
    setSearching(true);
    setError(null);
    try {
      const found = await invokeCommand("hf_search", { query: text, filters: apiFilters(state) });
      if (id === request.current) setResults(found);
    } catch (err: unknown) {
      if (id === request.current) setError(toHfError(err));
    } finally {
      if (id === request.current) setSearching(false);
    }
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    void runSearch(query, filters);
  };

  // Sort, license and size are applied by Hugging Face, so they need a new search
  const changeFilters = (next: FilterState) => {
    const api = JSON.stringify(apiFilters(next));
    setFilters(next);
    if (api !== JSON.stringify(apiFilters(filters))) void runSearch(query, next);
  };

  const showCurated = results === null;
  const candidates: Candidate[] = showCurated
    ? curated.map((m) => ({ id: m.repo, parameterCount: m.parameters, moe: m.moe, summary: null }))
    : results.map((r) => ({ id: r.id, parameterCount: r.parameterCount, moe: r.moe, summary: r }));
  const visible = new Set(candidates.filter((c) => keep(c, filters, plans)).map((c) => c.id));
  const byId = new Map(candidates.map((c) => [c.id, c]));

  const item = (id: string) => {
    const candidate = byId.get(id);
    return (
      candidate && (
        <RepoItem key={id} candidate={candidate} selected={id === selected} onSelect={() => onSelect(id)} />
      )
    );
  };

  return (
    <section aria-label={t("hf.search.title")} className="flex min-h-0 w-72 shrink-0 flex-col gap-2.5 xl:w-80">
      <SectionLabel>{t("hf.search.title")}</SectionLabel>
      <form onSubmit={submit} className="flex gap-2">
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
      <div className="flex shrink-0 flex-col gap-2.5">
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            aria-expanded={filtersOpen}
            aria-controls={filtersId}
            onClick={() => setFiltersOpen((open) => !open)}
            className="flex items-center gap-1.5 self-start rounded-control text-xs font-medium text-text-soft hover:text-text"
          >
            <ChevronRight aria-hidden="true" className={`size-3.5 transition-transform ${filtersOpen ? "rotate-90" : ""}`} />
            <SlidersHorizontal aria-hidden="true" className="size-3.5" />
            {t("hf.filters.label")}
            {activeFilters > 0 && (
              <span className="rounded-full bg-accent px-1.5 tabular-nums text-on-accent">
                {activeFilters}
                <span className="sr-only">{` ${t("hf.filters.active", { count: activeFilters })}`}</span>
              </span>
            )}
          </button>
          {!showCurated && (
            <button
              type="button"
              onClick={() => {
                request.current += 1;
                setResults(null);
                setSearching(false);
              }}
              className="text-xs text-accent hover:underline"
            >
              {t("hf.curated.back")}
            </button>
          )}
        </div>
        <div id={filtersId} hidden={!filtersOpen}>
          <SearchFiltersForm value={filters} onChange={changeFilters} />
        </div>
        {error && <HfErrorAlert error={error} />}
        {searching && (
          <p role="status" className="text-muted">
            {t("hf.search.searching")}
          </p>
        )}
      </div>
      {/* Only the list scrolls, so the search box and filters stay in reach */}
      <div className="-mx-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto px-1 pb-1">
        <p className="text-xs text-muted">
          {filters.use ? t("hf.filters.useHint") : t(showCurated ? "hf.curated.hint" : "hf.search.hint")}
        </p>
        {showCurated ? (
          <div className="flex flex-col gap-3" aria-label={t("hf.curated.title")}>
            {USE_CASES.map((use) => {
              const group = curated.filter((m) => m.use === use && visible.has(m.repo));
              if (group.length === 0) return null;
              return (
                <section key={use} aria-label={t(`hf.use.${use}`)} className="flex flex-col gap-2">
                  <h3 className="text-xs font-semibold text-muted">{t(`hf.use.${use}`)}</h3>
                  <ul className="flex flex-col gap-2">{group.map((m) => item(m.repo))}</ul>
                </section>
              );
            })}
            {visible.size === 0 && <p className="text-muted">{t("hf.filters.noneMatch")}</p>}
          </div>
        ) : (
          !searching && (
            <>
              {results.length === 0 && <p className="text-muted">{t("hf.search.none")}</p>}
              {results.length > 0 && visible.size === 0 && <p className="text-muted">{t("hf.filters.noneMatch")}</p>}
              {visible.size > 0 && (
                <ul className="flex flex-col gap-2" aria-label={t("hf.search.results")}>
                  {results.filter((r) => visible.has(r.id)).map((r) => item(r.id))}
                </ul>
              )}
            </>
          )
        )}
      </div>
    </section>
  );
}

interface RepoItemProps {
  candidate: Candidate;
  selected: boolean;
  onSelect: () => void;
}

function RepoItem({ candidate, selected, onSelect }: RepoItemProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const ref = useRef<HTMLLIElement>(null);
  const [seen, setSeen] = useState(false);
  const quick = useQuickPlan(candidate.id, seen);
  const repo = candidate.summary;
  const compact = new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 1 });

  // Plans are read only for repos that scroll into view
  useEffect(() => {
    const element = ref.current;
    if (!element || seen) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) setSeen(true);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [seen]);

  return (
    <li ref={ref}>
      <button
        type="button"
        aria-current={selected}
        onClick={onSelect}
        className={`flex w-full flex-col gap-2 rounded-tile border p-3 text-left transition-colors ${
          selected ? "border-accent bg-active" : "border-border bg-panel hover:bg-active"
        }`}
      >
        <span className="text-sm font-semibold break-all">{candidate.id}</span>
        <span className="flex flex-wrap items-center gap-1.5">
          {candidate.parameterCount !== null && (
            <Badge label={formatParameterCount(candidate.parameterCount, locale)} />
          )}
          {candidate.moe && <Badge label={t("hf.filters.moe")} tone="info" />}
          {repo && <Badge label={t("hf.downloads", { value: compact.format(repo.downloads) })} />}
          {repo && <Badge label={repo.license ?? t("hf.noLicense")} tone={repo.license ? "info" : "neutral"} />}
          {repo && repo.gated !== "open" && <Badge label={t(`hf.gate.${repo.gated}`)} tone="tight" />}
        </span>
        <span className="flex flex-wrap items-center gap-1.5">
          <FitBadge quick={quick} />
        </span>
      </button>
    </li>
  );
}
