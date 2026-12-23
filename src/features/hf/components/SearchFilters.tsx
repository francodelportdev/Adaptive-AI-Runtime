import { useId } from "react";
import { useTranslation } from "react-i18next";
import { SEARCH_SORTS, type SearchFilters, type SearchSort, USE_CASES, type UseCase } from "../types";

export const SIZE_RANGES = ["any", "upTo2", "2to5", "5to10", "10to20", "20to40", "over40"] as const;
export type SizeRange = (typeof SIZE_RANGES)[number];

// Bounds in parameters; the gaps between ranges cover rounding such as 4.02B for "4B"
export const SIZE_BOUNDS: Record<SizeRange, [number | null, number | null]> = {
  any: [null, null],
  upTo2: [null, 2.5e9],
  "2to5": [2.5e9, 5.5e9],
  "5to10": [5.5e9, 10.5e9],
  "10to20": [10.5e9, 21e9],
  "20to40": [21e9, 41e9],
  over40: [41e9, null],
};

// Ids Hugging Face uses in its license filter
export const LICENSES = ["apache-2.0", "mit", "gemma", "llama3.1", "llama3.2", "other"] as const;

export type Architecture = "any" | "dense" | "moe";

export interface FilterState {
  sort: SearchSort;
  license: string | null;
  size: SizeRange;
  use: UseCase | null;
  architecture: Architecture;
  fitsOnly: boolean;
}

export const DEFAULT_FILTERS: FilterState = {
  sort: "downloads",
  license: null,
  size: "any",
  use: null,
  architecture: "any",
  fitsOnly: false,
};

export function apiFilters(state: FilterState): SearchFilters {
  const [minParameters, maxParameters] = SIZE_BOUNDS[state.size];
  return { sort: state.sort, license: state.license, minParameters, maxParameters };
}

interface SearchFiltersProps {
  value: FilterState;
  onChange: (next: FilterState) => void;
}

export function SearchFiltersForm({ value, onChange }: SearchFiltersProps) {
  const { t } = useTranslation();
  const id = useId();
  const set = <K extends keyof FilterState>(key: K, next: FilterState[K]) => onChange({ ...value, [key]: next });
  const select = "min-w-0 rounded-control border border-border-strong bg-panel-2 px-1.5 py-0.5 text-xs";
  const changed = JSON.stringify(value) !== JSON.stringify(DEFAULT_FILTERS);

  return (
    <fieldset className="grid grid-cols-2 gap-x-2 gap-y-1.5 text-xs">
      <legend className="sr-only">{t("hf.filters.label")}</legend>
      <label htmlFor={`${id}-size`} className="flex flex-col gap-0.5 text-muted">
        {t("hf.filters.size")}
        <select
          id={`${id}-size`}
          className={select}
          value={value.size}
          onChange={(e) => set("size", e.currentTarget.value as SizeRange)}
        >
          {SIZE_RANGES.map((range) => (
            <option key={range} value={range}>
              {t(`hf.filters.sizes.${range}`)}
            </option>
          ))}
        </select>
      </label>
      <label htmlFor={`${id}-license`} className="flex flex-col gap-0.5 text-muted">
        {t("hf.filters.license")}
        <select
          id={`${id}-license`}
          className={select}
          value={value.license ?? ""}
          onChange={(e) => set("license", e.currentTarget.value || null)}
        >
          <option value="">{t("hf.filters.any")}</option>
          {LICENSES.map((license) => (
            <option key={license} value={license}>
              {license === "other" ? t("hf.filters.otherLicense") : license}
            </option>
          ))}
        </select>
      </label>
      <label htmlFor={`${id}-use`} className="flex flex-col gap-0.5 text-muted">
        {t("hf.filters.use")}
        <select
          id={`${id}-use`}
          className={select}
          value={value.use ?? ""}
          onChange={(e) => set("use", (e.currentTarget.value || null) as UseCase | null)}
        >
          <option value="">{t("hf.filters.any")}</option>
          {USE_CASES.map((use) => (
            <option key={use} value={use}>
              {t(`hf.use.${use}`)}
            </option>
          ))}
        </select>
      </label>
      <label htmlFor={`${id}-arch`} className="flex flex-col gap-0.5 text-muted">
        {t("hf.filters.architecture")}
        <select
          id={`${id}-arch`}
          className={select}
          value={value.architecture}
          onChange={(e) => set("architecture", e.currentTarget.value as Architecture)}
        >
          <option value="any">{t("hf.filters.any")}</option>
          <option value="dense">{t("hf.filters.dense")}</option>
          <option value="moe">{t("hf.filters.moe")}</option>
        </select>
      </label>
      <label htmlFor={`${id}-sort`} className="flex flex-col gap-0.5 text-muted">
        {t("hf.filters.sort")}
        <select
          id={`${id}-sort`}
          className={select}
          value={value.sort}
          onChange={(e) => set("sort", e.currentTarget.value as SearchSort)}
        >
          {SEARCH_SORTS.map((sort) => (
            <option key={sort} value={sort}>
              {t(`hf.filters.sorts.${sort}`)}
            </option>
          ))}
        </select>
      </label>
      <label className="flex items-end gap-2 pb-0.5 text-text">
        <input
          type="checkbox"
          checked={value.fitsOnly}
          onChange={(e) => set("fitsOnly", e.currentTarget.checked)}
          className="accent-accent"
        />
        {t("hf.filters.fits")}
      </label>
      {changed && (
        <button
          type="button"
          onClick={() => onChange(DEFAULT_FILTERS)}
          className="col-span-2 justify-self-end text-accent hover:underline"
        >
          {t("hf.filters.reset")}
        </button>
      )}
    </fieldset>
  );
}
