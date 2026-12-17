import { useTranslation } from "react-i18next";
import { useRuntime } from "../runtime/RuntimeProvider";

export function CurrentBackend() {
  const { t } = useTranslation();
  const { backend } = useRuntime();

  return (
    <div className="rounded-md border border-neutral-800 bg-neutral-950 px-3 py-2 text-sm">
      {backend.status === "checking" && <p className="text-neutral-400">{t("settings.llamaServer.checking")}</p>}
      {backend.status === "found" && (
        <>
          <p className="flex items-center gap-2 text-emerald-300">
            <span className="h-2 w-2 rounded-full bg-emerald-400" />
            {backend.info.build === null
              ? t("settings.llamaServer.foundUnknownBuild")
              : t("settings.llamaServer.found", { build: backend.info.build })}
            {backend.info.commit && <span className="text-xs text-neutral-500">({backend.info.commit})</span>}
          </p>
          <p className="mt-1 truncate font-mono text-xs text-neutral-400" title={backend.info.path}>
            {backend.info.path}
          </p>
          <p className="mt-1 text-xs text-neutral-300">{t("settings.llamaServer.activeSource")} {t(`settings.llamaServer.sources.${backend.info.source}`)}</p>
        </>
      )}
      {backend.status === "missing" && (
        <p className="flex items-center gap-2 text-red-300">
          <span className="h-2 w-2 rounded-full bg-red-400" />
          {t(`runtime.errors.${backend.error.kind}`)}
        </p>
      )}
    </div>
  );
}
