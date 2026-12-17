import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { useRuntime } from "../../runtime/RuntimeProvider";
import { useBackends } from "../BackendsProvider";

export function InstalledBackends() {
  const { t, i18n } = useTranslation();
  const { registry, installing, setActive, uninstall } = useBackends();
  const overridden = useRuntime().customPath !== null;
  const date = (unix: number) =>
    new Intl.DateTimeFormat(i18n.resolvedLanguage, { dateStyle: "medium" }).format(unix * 1000);

  return (
    <div>
      <p className="mb-2 text-sm text-neutral-400">{t("backends.installedTitle")}</p>
      {registry.installed.length === 0 && <p className="text-sm text-neutral-500">{t("backends.noneInstalled")}</p>}
      <ul className="flex flex-col divide-y divide-neutral-800">
        {registry.installed.map((backend) => {
          const active = backend.id === registry.active;
          return (
            <li key={backend.id} className="flex items-center justify-between gap-4 py-2.5">
              <div className="min-w-0">
                <p className="flex items-center gap-2 text-sm text-neutral-100" title={backend.serverPath}>
                  {t("backends.buildVariant", { build: backend.build, variant: backend.variant })}
                  {active && (
                    <span
                      className={`rounded border px-1.5 text-xs ${
                        overridden ? "border-neutral-700 text-neutral-400" : "border-emerald-800 text-emerald-300"
                      }`}
                    >
                      {t(overridden ? "backends.activeOverridden" : "backends.active")}
                    </span>
                  )}
                  {backend.id === registry.previous && (
                    <span className="rounded border border-neutral-700 px-1.5 text-xs text-neutral-400">
                      {t("backends.previous")}
                    </span>
                  )}
                </p>
                <p className="text-xs text-neutral-500">
                  {t("backends.installedOn", { date: date(backend.installedAtUnix) })} ·{" "}
                  {t(backend.checksumVerified ? "backends.verified" : "backends.notVerified")}
                </p>
                {backend.devices?.map((device) => (
                  <p key={device} className="truncate text-xs text-neutral-500">
                    {device}
                  </p>
                ))}
              </div>
              <div className="flex gap-2">
                {!active && (
                  <Button disabled={installing !== null} onClick={() => void setActive(backend.id)}>
                    {t("backends.setActive")}
                  </Button>
                )}
                <Button disabled={installing !== null} onClick={() => void uninstall(backend.id)}>
                  {t("backends.uninstall")}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
