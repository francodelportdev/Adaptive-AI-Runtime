import { useTranslation } from "react-i18next";
import { InfoList } from "../../../components/InfoList";
import { SectionLabel } from "../../../components/SectionLabel";
import { StatTile } from "../../../components/StatTile";
import { StatusText } from "../../../components/StatusPill";
import { LogsPanel } from "../../runtime/components/LogsPanel";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { RUNTIME_STATE_TONES } from "../../runtime/stateTones";
import { useChat } from "../ChatProvider";

export function SessionPanel() {
  const { t, i18n } = useTranslation();
  const { status, logs } = useRuntime();
  const { messages } = useChat();
  const timings = messages.filter((message) => message.timings !== null).pop()?.timings ?? null;

  const number = (value: number) =>
    new Intl.NumberFormat(i18n.resolvedLanguage, { maximumFractionDigits: 1 }).format(value);
  const speed = (value: number | undefined) => (value === undefined ? "—" : number(value));

  return (
    <aside
      aria-label={t("chat.session.title")}
      className="flex w-72 shrink-0 flex-col gap-4.5 overflow-y-auto border-l border-border px-5 py-5.5"
    >
      <SectionLabel>{t("chat.session.title")}</SectionLabel>

      <div className="flex flex-col gap-2">
        <dl className="grid grid-cols-2 gap-2">
          <StatTile
            label={t("chat.session.generation")}
            value={speed(timings?.generatedTokensPerSecond)}
            suffix={` ${t("chat.speedUnit")}`}
          />
          <StatTile
            label={t("chat.session.prompt")}
            value={speed(timings?.promptTokensPerSecond)}
            suffix={` ${t("chat.speedUnit")}`}
          />
        </dl>
        <p className="text-xs text-muted">
          {t(timings ? "chat.session.measured" : "chat.session.notMeasured")}
        </p>
      </div>

      <InfoList
        items={[
          {
            label: t("chat.session.status"),
            value: (
              <StatusText tone={RUNTIME_STATE_TONES[status.state]} label={t(`runtime.states.${status.state}`)} />
            ),
          },
          ...(status.model
            ? [
                { label: t("recommendation.contextSize"), value: <Mono>{number(status.model.contextSize)}</Mono> },
                { label: t("recommendation.gpuLayers"), value: <Mono>{number(status.model.gpuLayers)}</Mono> },
                {
                  label: t("recommendation.threads"),
                  value:
                    status.model.threads === null ? (
                      t("chat.session.automatic")
                    ) : (
                      <Mono>{number(status.model.threads)}</Mono>
                    ),
                },
              ]
            : []),
        ]}
      />

      <div className="mt-auto">
        <LogsPanel logs={logs} />
      </div>
    </aside>
  );
}

function Mono({ children }: { children: string }) {
  return <span className="font-mono">{children}</span>;
}
