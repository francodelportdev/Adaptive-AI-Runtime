import { useTranslation } from "react-i18next";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { UsageBar } from "../../../components/UsageBar";
import { formatBytes } from "../../../lib/format";
import { useDownloads } from "../DownloadsProvider";
import { HfErrorAlert } from "./HfErrorAlert";

// Hidden while nothing is downloading, paused or failed
export function DownloadsPanel({ onShowLibrary }: { onShowLibrary: (id: string) => void }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { active, partials, error, lastDownloaded, resume, cancel, discard, dismissError, dismissDownloaded } =
    useDownloads();
  if (!active && partials.length === 0 && !error && !lastDownloaded) return null;

  const bytes = (received: number, total: number) =>
    t("hf.progress.bytes", { received: formatBytes(received, locale), total: formatBytes(total, locale) });

  return (
    <Card title={t("hf.downloadsTitle")}>
      {error && (
        <div className="flex flex-col gap-2">
          <HfErrorAlert error={error} />
          <div>
            <Button onClick={dismissError}>{t("hf.dismiss")}</Button>
          </div>
        </div>
      )}

      {active && (
        <div className="flex items-center gap-3">
          <div className="min-w-0 flex-1">
            <p className="mb-1.5 text-sm font-medium break-all">
              {active.repo} · <span className="tabular-nums">{active.quant}</span>
            </p>
            <UsageBar
              role="progressbar"
              className="bg-accent"
              label={t(`hf.progress.${active.phase}`)}
              used={active.receivedBytes}
              total={active.totalBytes}
            />
            <p className="mt-1.5 tabular-nums text-xs text-muted">
              {t(`hf.progress.${active.phase}`)} · {bytes(active.receivedBytes, active.totalBytes)}
            </p>
          </div>
          <Button onClick={cancel} disabled={active.phase === "verifying" || active.phase === "done"}>
            {t("hf.pause")}
          </Button>
        </div>
      )}

      {partials.length > 0 && (
        <ul className="flex flex-col gap-2" aria-label={t("hf.paused")}>
          {partials.map((partial) => (
            <li key={partial.id} className="flex items-center gap-3 rounded-tile bg-panel-2 px-3 py-2.5">
              <div className="min-w-0 flex-1">
                <p className="text-sm break-all">
                  {partial.repo} · <span className="tabular-nums">{partial.quant}</span>
                </p>
                <p className="tabular-nums text-xs text-muted">
                  {t("hf.paused")} · {bytes(partial.receivedBytes, partial.totalBytes)}
                </p>
              </div>
              <Button primary disabled={active !== null} onClick={() => void resume(partial.id)}>
                {t("hf.resume")}
              </Button>
              <Button danger onClick={() => void discard(partial.id)}>
                {t("hf.discard")}
              </Button>
            </li>
          ))}
        </ul>
      )}

      {lastDownloaded && !active && (
        <div className="flex items-center justify-between gap-3 rounded-tile border border-accent/30 bg-accent/10 px-4 py-3">
          <p className="text-accent">{t("hf.downloaded", { id: lastDownloaded.id })}</p>
          <Button
            onClick={() => {
              dismissDownloaded();
              onShowLibrary(lastDownloaded.id);
            }}
          >
            {t("hf.showInLibrary")}
          </Button>
        </div>
      )}
    </Card>
  );
}
