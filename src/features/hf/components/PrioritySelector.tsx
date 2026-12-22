import { useId } from "react";
import { useTranslation } from "react-i18next";
import { QUANT_PRIORITIES, type QuantPriority } from "../types";

interface PrioritySelectorProps {
  value: QuantPriority;
  onChange: (priority: QuantPriority) => void;
}

export function PrioritySelector({ value, onChange }: PrioritySelectorProps) {
  const { t } = useTranslation();
  const labelId = useId();
  return (
    <div className="flex flex-wrap items-center gap-2.5">
      <span id={labelId} className="text-xs text-muted">
        {t("hf.priority.label")}
      </span>
      <div role="radiogroup" aria-labelledby={labelId} className="flex rounded-control border border-border-strong p-0.5">
        {QUANT_PRIORITIES.map((priority) => (
          <button
            key={priority}
            type="button"
            role="radio"
            aria-checked={priority === value}
            title={t(`hf.priority.hints.${priority}`)}
            onClick={() => onChange(priority)}
            className={`rounded-[6px] px-3 py-1 text-ui transition-colors ${
              priority === value ? "bg-accent/12 font-semibold text-accent" : "text-text-soft hover:text-text"
            }`}
          >
            {t(`hf.priority.options.${priority}`)}
          </button>
        ))}
      </div>
    </div>
  );
}
