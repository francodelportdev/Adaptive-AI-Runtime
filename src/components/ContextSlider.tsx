import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { contextSteps, visibleTicks } from "../lib/context";
import { formatTokensShort } from "../lib/format";

interface ContextSliderProps {
  value: number;
  recommended: number;
  max: number;
  hint?: string;
  onChange: (value: number) => void;
}

// Must match the thumb width set for .context-slider in index.css
const THUMB_WIDTH_PX = 24;

// The thumb travels across the track minus its own width, so its center is offset by half
function thumbCenter(ratio: number): string {
  return `calc(${THUMB_WIDTH_PX / 2}px + (100% - ${THUMB_WIDTH_PX}px) * ${ratio})`;
}

// Labels at the ends stay inside the track instead of centering on the thumb
function labelPosition(index: number, last: number): { className: string; style: CSSProperties } {
  if (index === 0) return { className: "", style: { left: 0 } };
  if (index === last) return { className: "", style: { right: 0 } };
  return { className: "-translate-x-1/2", style: { left: thumbCenter(index / last) } };
}

export function ContextSlider({ value, recommended, max, hint, onChange }: ContextSliderProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const steps = contextSteps(max, recommended);
  const index = Math.max(0, steps.indexOf(value));
  const recommendedIndex = steps.indexOf(recommended);
  const last = Math.max(1, steps.length - 1);
  const tokens = t("recommendation.context.tokens", { value: new Intl.NumberFormat(locale).format(value) });
  const fill: CSSProperties & { "--slider-fill": string } = { "--slider-fill": thumbCenter(index / last) };
  const recommendedLabel = labelPosition(recommendedIndex, last);

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between gap-4">
        <label htmlFor="context-slider" className="font-semibold">
          {t("recommendation.context.label")}
          <span className="ml-2 tabular-nums text-xs font-normal text-muted">{tokens}</span>
        </label>
        {hint && <span className="text-xs text-muted">{hint}</span>}
      </div>
      <div>
        <input
          id="context-slider"
          type="range"
          min={0}
          max={last}
          step={1}
          value={index}
          aria-valuetext={tokens}
          onChange={(e) => {
            const next = steps[Number(e.currentTarget.value)];
            if (next !== undefined) onChange(next);
          }}
          className="context-slider block w-full"
          style={fill}
        />
        <div className="relative mt-0.5 h-4 tabular-nums text-label text-muted">
          {visibleTicks(steps.length, recommendedIndex).map((tick) => {
            const { className, style } = labelPosition(tick, last);
            return (
              <span key={tick} aria-hidden="true" className={`absolute ${className}`} style={style}>
                {formatTokensShort(steps[tick] ?? 0, locale)}
              </span>
            );
          })}
          {recommendedIndex >= 0 && (
            <button
              type="button"
              onClick={() => onChange(recommended)}
              className={`absolute rounded-xs whitespace-nowrap text-accent hover:underline ${recommendedLabel.className}`}
              style={recommendedLabel.style}
            >
              {formatTokensShort(recommended, locale)} <span aria-hidden="true">▲</span>{" "}
              {t("recommendation.context.recommended")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
