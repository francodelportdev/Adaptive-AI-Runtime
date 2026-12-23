import type { TFunction } from "i18next";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { UsageBar } from "../../../components/UsageBar";
import { formatBytes } from "../../../lib/format";
import { useBackends } from "../../backends/BackendsProvider";
import { variantLabel } from "../../backends/variantLabel";
import { downloadName } from "../../hf/downloadName";
import { failureMessage, useDownloads } from "../../hf/DownloadsProvider";
import { progressDetail } from "../progressText";
import { CancelDownloadDialog } from "./CancelDownloadDialog";

// What the cancel dialog is asking about
type Pending = { kind: "model"; id: string; name: string; received: number } | { kind: "backend"; name: string };

// Every download with its controls: the running one, a backend install and the paused ones
export function DownloadList() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { active, partials, failure, resume, pause, discard, retry, dismissFailure } = useDownloads();
  const { installing, progress: install, cancelInstall } = useBackends();
  const [pending, setPending] = useState<Pending | null>(null);

  const paused = partials.filter((p) => p.id !== active?.id);
  // A failure with saved parts shows on its paused row; one without has a row of its own
  const failureRow = failure !== null && !paused.some((p) => p.id === failure.id) ? failure : null;
  const bytes = (received: number, total: number) =>
    t("hf.progress.bytes", { received: formatBytes(received, locale), total: formatBytes(total, locale) });

  if (!active && !installing && paused.length === 0 && !failureRow) {
    return <p className="text-muted">{t("downloads.empty")}</p>;
  }

  return (
    <>
      <ul className="flex flex-col gap-2.5" aria-label={t("downloads.title")}>
        {active && (
          <Row
            name={downloadName(active.repo, active.quant)}
            detail={progressDetail(t, active, locale)}
            bytes={bytes(active.receivedBytes, active.totalBytes)}
            progress={{ received: active.receivedBytes, total: active.totalBytes }}
          >
            <Button onClick={pause} disabled={active.phase === "verifying" || active.phase === "done"}>
              {t("downloads.pause")}
            </Button>
            <Button
              danger
              disabled={active.phase === "verifying" || active.phase === "done"}
              onClick={() =>
                setPending({
                  kind: "model",
                  id: active.id,
                  name: downloadName(active.repo, active.quant),
                  received: active.receivedBytes,
                })
              }
            >
              {t("downloads.cancel")}
            </Button>
          </Row>
        )}

        {installing && (
          <Row
            name={t("downloads.backendName", { variant: variantLabel(installing) })}
            detail={
              install
                ? t(`downloads.backendPhase.${install.phase}`)
                : t("downloads.backendPhase.preparing")
            }
            bytes={install ? bytes(install.receivedBytes, install.totalBytes) : null}
            progress={install ? { received: install.receivedBytes, total: install.totalBytes } : null}
          >
            <Button
              danger
              onClick={() =>
                setPending({ kind: "backend", name: t("downloads.backendName", { variant: variantLabel(installing) }) })
              }
            >
              {t("downloads.cancel")}
            </Button>
          </Row>
        )}

        {paused.map((partial) => {
          const name = downloadName(partial.repo, partial.quant);
          const failed = failure?.id === partial.id ? failure : null;
          return (
            <Row
              key={partial.id}
              name={name}
              detail={t("downloads.paused")}
              bytes={bytes(partial.receivedBytes, partial.totalBytes)}
              progress={{ received: partial.receivedBytes, total: partial.totalBytes }}
              alert={
                failed && (
                  <Alert
                    tone={failed.error.kind === "network" ? "tight" : "danger"}
                    message={failureMessage(t, { ...failed, ...partial }, locale)}
                    detail={failed.error.message}
                    collapseDetail
                  />
                )
              }
            >
              <Button primary disabled={active !== null} onClick={() => void resume(partial.id)}>
                {t("downloads.resume")}
              </Button>
              <Button
                danger
                onClick={() => setPending({ kind: "model", id: partial.id, name, received: partial.receivedBytes })}
              >
                {t("downloads.cancel")}
              </Button>
            </Row>
          );
        })}

        {failureRow && (
          <Row
            name={downloadName(failureRow.repo, failureRow.quant)}
            detail={t("downloads.failed")}
            bytes={null}
            progress={null}
            alert={
              <Alert
                message={failureMessage(t, failureRow, locale)}
                detail={failureRow.error.message}
                collapseDetail
              />
            }
          >
            <Button primary disabled={active !== null} onClick={() => void retry(failureRow)}>
              {t("downloads.retry")}
            </Button>
            <Button onClick={dismissFailure}>{t("downloads.dismiss")}</Button>
          </Row>
        )}
      </ul>

      {pending && (
        <CancelDownloadDialog
          name={pending.name}
          discarded={
            pending.kind === "model"
              ? savedAmountOrNothing(t, pending.received, locale)
              : null
          }
          onCancel={() => setPending(null)}
          onConfirm={() => {
            setPending(null);
            if (pending.kind === "model") void discard(pending.id);
            else cancelInstall();
          }}
        />
      )}
    </>
  );
}

function savedAmountOrNothing(t: TFunction, received: number, locale: string): string {
  return received > 0 ? formatBytes(received, locale) : t("downloads.cancelConfirm.nothing");
}

interface RowProps {
  name: string;
  detail: string;
  bytes: string | null;
  progress: { received: number; total: number } | null;
  alert?: ReactNode;
  children: ReactNode;
}

function Row({ name, detail, bytes, progress, alert, children }: RowProps) {
  return (
    <li className="flex flex-col gap-2 rounded-tile bg-panel-2 px-3.5 py-3">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="mb-1.5 truncate text-sm font-medium" title={name}>
            {name}
          </p>
          {progress && (
            <UsageBar
              role="progressbar"
              className="bg-accent"
              label={name}
              used={progress.received}
              total={progress.total}
            />
          )}
          <p className="mt-1.5 tabular-nums text-xs text-muted">
            {detail}
            {bytes && ` · ${bytes}`}
          </p>
        </div>
        <div className="flex shrink-0 gap-2">{children}</div>
      </div>
      {alert}
    </li>
  );
}
