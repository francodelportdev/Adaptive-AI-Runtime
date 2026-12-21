import { useTranslation } from "react-i18next";
import { TONE_TEXT, type Tone } from "../../../components/tones";
import { formatPercent, formatSpeed } from "../../../lib/format";
import { useBenchmark } from "../../benchmark/BenchmarkProvider";
import type { BackendBenchmark } from "../../benchmark/types";
import { useBackends } from "../BackendsProvider";
import { variantLabel } from "../variantLabel";

type Outcome = "faster" | "slower" | "similar";
const TONES: Record<Outcome, Tone> = { faster: "accent", slower: "tight", similar: "neutral" };

// The last saved comparison of a variant, preferably against the one in use
export function VariantMeasurement({ variant }: { variant: string }) {
  const { t, i18n } = useTranslation();
  const { comparisons } = useBenchmark();
  const { registry } = useBackends();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const inUse = registry.installed.find((b) => b.id === registry.active)?.variant;

  const measured = comparisons
    .filter((c) => c.active.variant !== c.candidate.variant)
    .flatMap((saved) => {
      const { active, candidate } = saved;
      if (candidate.variant === variant) return [{ saved, own: candidate, other: active }];
      if (active.variant === variant) return [{ saved, own: active, other: candidate }];
      return [];
    });
  const best = measured.find((m) => m.other.variant === inUse) ?? measured[0];
  if (!best) return null;

  const { saved, own, other } = best;
  const speed = ({ result }: BackendBenchmark) => result.generationTokensPerSecond;
  const outcome: Outcome =
    saved.verdict === "similar" ? "similar" : speed(own) > speed(other) ? "faster" : "slower";
  const name = other.variant === null ? t("benchmark.backends.unmanaged") : variantLabel(other.variant);

  return (
    <div className="flex flex-col gap-0.5 text-xs">
      <p className={`font-medium ${TONE_TEXT[TONES[outcome]]}`}>
        {t(`benchmark.backends.measured.${outcome}`, {
          percent: formatPercent(Math.abs(speed(own) - speed(other)), speed(other), locale),
          other: name,
        })}
      </p>
      <p className="break-words text-muted">
        {t("benchmark.backends.measured.detail", {
          own: formatSpeed(speed(own), locale),
          other: formatSpeed(speed(other), locale),
          model: saved.model,
          build: own.build ?? "—",
          date: new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(saved.measuredAtUnix * 1000),
        })}
      </p>
    </div>
  );
}
