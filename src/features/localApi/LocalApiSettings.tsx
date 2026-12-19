import { useCallback, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../components/Alert";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { StatusText } from "../../components/StatusPill";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import { LOCAL_API_ERROR_KINDS, type LocalApiError, type LocalApiStatus } from "./types";
import { useClipboard } from "./useClipboard";

const MIN_PORT = 1024;
const MAX_PORT = 65535;
const KEY_BYTES = 24;

function toLocalApiError(error: unknown): LocalApiError {
  const kind =
    typeof error === "object" && error !== null && "kind" in error
      ? LOCAL_API_ERROR_KINDS.find((k) => k === error.kind)
      : undefined;
  return { kind: kind ?? "unknown", message: getErrorMessage(error) };
}

function generateKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(KEY_BYTES));
  return `sk-local-${Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("")}`;
}

function validPort(value: string): number | null {
  const port = Number(value);
  return Number.isInteger(port) && port >= MIN_PORT && port <= MAX_PORT ? port : null;
}

export function LocalApiSettings() {
  const { t } = useTranslation();
  const portId = useId();
  const keyId = useId();
  const { copied, copy } = useClipboard();
  const [status, setStatus] = useState<LocalApiStatus | null>(null);
  const [port, setPort] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<LocalApiError | null>(null);

  const show = useCallback((next: LocalApiStatus) => {
    setStatus(next);
    setPort(String(next.settings.port));
    setApiKey(next.settings.apiKey ?? "");
  }, []);

  useEffect(() => {
    invokeCommand("get_local_api").then(show, (err: unknown) => setFailure(toLocalApiError(err)));
  }, [show]);

  if (!status) {
    return (
      <Card title={t("localApi.title")}>
        {failure ? (
          <Alert message={t(`localApi.errors.${failure.kind}`)} detail={failure.message} />
        ) : (
          <p className="text-muted">{t("localApi.loading")}</p>
        )}
      </Card>
    );
  }

  const parsedPort = validPort(port);
  const trimmedKey = apiKey.trim();
  const changed =
    parsedPort !== status.settings.port || (trimmedKey || null) !== status.settings.apiKey;

  const apply = async (enabled: boolean) => {
    if (parsedPort === null) return;
    setSaving(true);
    setFailure(null);
    try {
      show(
        await invokeCommand("set_local_api", {
          settings: { enabled, port: parsedPort, apiKey: trimmedKey || null },
        }),
      );
    } catch (err: unknown) {
      setFailure(toLocalApiError(err));
    } finally {
      setSaving(false);
    }
  };

  const { enabled } = status.settings;
  const error = failure ?? status.error;
  const running = status.baseUrl !== null;
  const copyLabel = (key: string) =>
    copied?.key === key ? t(copied.ok ? "localApi.copied" : "localApi.copyFailed") : t("localApi.copy");

  return (
    <Card
      title={t("localApi.title")}
      aside={
        <StatusText
          tone={running ? "accent" : enabled ? "danger" : "neutral"}
          label={t(running ? "localApi.status.running" : enabled ? "localApi.status.failed" : "localApi.status.off")}
        />
      }
    >
      <p className="text-text-soft">{t("localApi.hint")}</p>

      {error && <Alert message={t(`localApi.errors.${error.kind}`)} detail={error.message} />}

      {running && status.baseUrl && (
        <div className="flex flex-col gap-1.5">
          <span className="text-xs text-muted">{t("localApi.baseUrl")}</span>
          <div className="flex items-center gap-2.5">
            <code className="min-w-0 flex-1 truncate rounded-tile bg-panel-2 px-3 py-2 font-mono text-xs">
              {status.baseUrl}
            </code>
            <Button onClick={() => void copy("url", status.baseUrl ?? "")}>{copyLabel("url")}</Button>
          </div>
        </div>
      )}

      <div className="flex flex-col gap-1.5">
        <label htmlFor={portId} className="text-xs text-muted">
          {t("localApi.port")}
        </label>
        <input
          id={portId}
          inputMode="numeric"
          value={port}
          onChange={(e) => setPort(e.currentTarget.value)}
          aria-invalid={parsedPort === null}
          className="w-28 rounded-control border border-border-strong bg-panel-2 px-3 py-1.5 font-mono text-ui"
        />
        {parsedPort === null && (
          <p className="text-xs text-danger">{t("localApi.invalidPort", { min: MIN_PORT, max: MAX_PORT })}</p>
        )}
      </div>

      <div className="flex flex-col gap-1.5">
        <label htmlFor={keyId} className="text-xs text-muted">
          {t("localApi.apiKey")}
        </label>
        <div className="flex items-center gap-2.5">
          <input
            id={keyId}
            value={apiKey}
            spellCheck={false}
            autoComplete="off"
            placeholder={t("localApi.noKey")}
            onChange={(e) => setApiKey(e.currentTarget.value)}
            className="min-w-0 flex-1 rounded-control border border-border-strong bg-panel-2 px-3 py-1.5 font-mono text-xs"
          />
          <Button onClick={() => setApiKey(generateKey())}>{t("localApi.generate")}</Button>
          <Button disabled={trimmedKey === ""} onClick={() => void copy("key", trimmedKey)}>
            {copyLabel("key")}
          </Button>
        </div>
        <p className="text-xs text-muted">{t("localApi.keyHint")}</p>
      </div>

      <div className="flex flex-wrap gap-2.5">
        <Button primary={!enabled} disabled={saving || parsedPort === null} onClick={() => void apply(!enabled)}>
          {t(enabled ? "localApi.turnOff" : "localApi.turnOn")}
        </Button>
        {changed && (
          <Button disabled={saving || parsedPort === null} onClick={() => void apply(enabled)}>
            {t(enabled ? "localApi.saveAndRestart" : "localApi.save")}
          </Button>
        )}
      </div>
    </Card>
  );
}
