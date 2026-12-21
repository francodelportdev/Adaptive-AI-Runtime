import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import { InfoList } from "../../../components/InfoList";
import { StatusText } from "../../../components/StatusPill";
import { formatBytes } from "../../../lib/format";
import { invokeCommand } from "../../../lib/tauri";
import type { NavTarget } from "../../../pages/types";
import type { LocalApiStatus } from "../../localApi/types";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { RUNTIME_STATE_TONES } from "../../runtime/stateTones";

interface StatusCardProps {
  freeBytes: number | null;
  onNavigate: (target: NavTarget) => void;
}

export function StatusCard({ freeBytes, onNavigate }: StatusCardProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { status } = useRuntime();
  const [api, setApi] = useState<LocalApiStatus | null>(null);

  useEffect(() => {
    invokeCommand("get_local_api").then(setApi, () => setApi(null));
  }, []);

  const link = (label: string, target: NavTarget) => (
    <button type="button" onClick={() => onNavigate(target)} className="text-right text-accent hover:underline">
      {label}
    </button>
  );

  return (
    <Card title={t("dashboard.status.title")}>
      <InfoList
        items={[
          {
            label: t("dashboard.status.model"),
            value: (
              <span className="flex flex-col items-end gap-0.5">
                <StatusText tone={RUNTIME_STATE_TONES[status.state]} label={t(`runtime.states.${status.state}`)} />
                {status.model ? (
                  <span className="break-all">{status.model.name}</span>
                ) : (
                  link(t("dashboard.status.loadModel"), { page: "models", tab: "library" })
                )}
              </span>
            ),
          },
          {
            label: t("dashboard.status.api"),
            value: (
              <span className="flex flex-col items-end gap-0.5">
                <StatusText
                  tone={api?.baseUrl ? "accent" : "neutral"}
                  label={t(api?.baseUrl ? "dashboard.status.apiOn" : "dashboard.status.apiOff")}
                />
                {link(t("dashboard.status.apiSettings"), { page: "settings", section: "localApi" })}
              </span>
            ),
          },
          {
            label: t("dashboard.status.disk"),
            value: freeBytes === null ? t("dashboard.status.unknown") : formatBytes(freeBytes, locale),
          },
        ]}
      />
    </Card>
  );
}
