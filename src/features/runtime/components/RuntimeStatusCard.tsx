import { useTranslation } from "react-i18next";
import { StatusText } from "../../../components/StatusPill";
import { Tooltip } from "../../../components/Tooltip";
import { TONE_TEXT } from "../../../components/tones";
import { useRuntime } from "../RuntimeProvider";
import { RUNTIME_STATE_TONES } from "../stateTones";

export function RuntimeStatusCard({ compact }: { compact: boolean }) {
  const { t } = useTranslation();
  const { status, backend } = useRuntime();

  const backendLabel = () => {
    if (backend.status === "checking") return t("runtime.card.checking");
    if (backend.status === "missing") return t("runtime.card.missing");
    if (backend.info.build === null) return t("runtime.card.unknownBuild");
    return t("runtime.card.build", { build: backend.info.build });
  };
  const detail =
    status.model?.name ??
    (backend.status === "found" ? t(`settings.llamaServer.sources.${backend.info.source}`) : null);

  if (compact) {
    const state = t(`runtime.states.${status.state}`);
    return (
      <Tooltip label={[t("runtime.card.title"), state, status.model?.name].filter(Boolean).join(" · ")}>
        <span role="status" className={`flex size-9 items-center justify-center ${TONE_TEXT[RUNTIME_STATE_TONES[status.state]]}`}>
          <span aria-hidden="true" className="size-2.5 rounded-full bg-current" />
          <span className="sr-only">{`${t("runtime.card.title")}: ${state}`}</span>
        </span>
      </Tooltip>
    );
  }

  return (
    <section
      aria-label={t("runtime.card.title")}
      className="flex flex-col gap-2 rounded-tile border border-border bg-panel p-3"
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-label tracking-[0.08em] text-muted uppercase">{t("runtime.card.title")}</span>
        <span role="status" className="flex">
          <StatusText tone={RUNTIME_STATE_TONES[status.state]} label={t(`runtime.states.${status.state}`)} />
        </span>
      </div>
      <p className="tabular-nums text-xs">{backendLabel()}</p>
      {detail && (
        <p className="truncate text-xs text-muted" title={detail}>
          {detail}
        </p>
      )}
    </section>
  );
}
