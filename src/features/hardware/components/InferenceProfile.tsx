import { useTranslation } from "react-i18next";
import { inferenceGpu } from "../inference";
import type { HardwareInfo } from "../types";

export function InferenceProfile({ hardware }: { hardware: HardwareInfo }) {
  const { t } = useTranslation();
  const gpuFailed = hardware.errors.some((e) => e.section === "gpu");
  const simd = (hardware.cpu?.simd ?? []).filter((f) => f === "AVX-512F" || f === "AVX2" || f === "FMA" || f === "NEON");

  const chips = [
    gpuFailed ? null : t(inferenceGpu(hardware.gpus) ? "hardware.profile.gpu" : "hardware.profile.cpu"),
    simd.length > 0 ? simd.join(" + ") : null,
  ].filter((chip) => chip !== null);
  if (chips.length === 0) return null;

  return (
    <section
      aria-label={t("hardware.profile.title")}
      className="flex flex-wrap items-center gap-4 rounded-card border border-border bg-panel px-5 py-4"
    >
      <h2 className="font-heading text-[15px] font-semibold">{t("hardware.profile.title")}</h2>
      <ul className="flex flex-wrap gap-2">
        {chips.map((chip) => (
          <li key={chip} className="rounded-full bg-panel-2 px-2.5 py-1 text-xs">
            {chip}
          </li>
        ))}
      </ul>
    </section>
  );
}
