import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { Button } from "../../../components/Button";
import { Card } from "../../../components/Card";
import { StatusText } from "../../../components/StatusPill";
import { getErrorMessage, invokeCommand } from "../../../lib/tauri";

// The token goes straight to the OS keyring and is never shown again
export function HfTokenSettings() {
  const { t } = useTranslation();
  const inputId = useId();
  const [saved, setSaved] = useState<boolean | null>(null);
  const [token, setToken] = useState("");
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    invokeCommand("get_hf_token_status").then(setSaved, () => setSaved(false));
  }, []);

  const save = async (value: string | null) => {
    setSaving(true);
    setFailure(null);
    try {
      setSaved(await invokeCommand("set_hf_token", { token: value }));
      setToken("");
    } catch (err: unknown) {
      setFailure(getErrorMessage(err) ?? "");
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card
      title={t("hf.token.title")}
      aside={
        saved !== null && (
          <StatusText tone={saved ? "accent" : "neutral"} label={t(saved ? "hf.token.saved" : "hf.token.none")} />
        )
      }
    >
      <p className="text-text-soft">{t("hf.token.hint")}</p>
      {failure !== null && <Alert message={t("hf.token.failed")} detail={failure} />}
      <div className="flex flex-col gap-1.5">
        <label htmlFor={inputId} className="text-xs text-muted">
          {t(saved ? "hf.token.replace" : "hf.token.label")}
        </label>
        <input
          id={inputId}
          type="password"
          value={token}
          spellCheck={false}
          autoComplete="off"
          placeholder="hf_…"
          onChange={(e) => setToken(e.currentTarget.value)}
          className="rounded-control border border-border-strong bg-panel-2 px-3 py-1.5 font-mono text-xs"
        />
      </div>
      <div className="flex flex-wrap gap-2.5">
        <Button primary disabled={saving || token.trim() === ""} onClick={() => void save(token.trim())}>
          {t("hf.token.save")}
        </Button>
        {saved && (
          <Button danger disabled={saving} onClick={() => void save(null)}>
            {t("hf.token.remove")}
          </Button>
        )}
      </div>
    </Card>
  );
}
