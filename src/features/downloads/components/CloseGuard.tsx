import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "../../../components/ConfirmDialog";
import { invokeCommand } from "../../../lib/tauri";
import { useBackends } from "../../backends/BackendsProvider";
import { useDownloads } from "../../hf/DownloadsProvider";

// Asks before the window closes in the middle of a download
export function CloseGuard() {
  const { t } = useTranslation();
  const { active } = useDownloads();
  const { installing } = useBackends();
  const [asking, setAsking] = useState(false);
  // The close handler is registered once, so it reads the current state from here
  const busy = useRef({ model: false, backend: false });
  busy.current = { model: active !== null, backend: installing !== null };

  useEffect(() => {
    const unlisten = getCurrentWindow().onCloseRequested((event) => {
      if (!busy.current.model && !busy.current.backend) return;
      event.preventDefault();
      setAsking(true);
    });
    return () => void unlisten.then((stop) => stop());
  }, []);

  if (!asking) return null;

  const close = async () => {
    // Pausing first writes out what is buffered, so all of it can be resumed
    if (busy.current.model) await invokeCommand("hf_cancel_download").catch(() => undefined);
    await getCurrentWindow().destroy();
  };

  return (
    <ConfirmDialog
      title={t("downloads.close.title")}
      confirmLabel={t("downloads.close.confirm")}
      cancelLabel={t("downloads.close.keep")}
      busy={false}
      onConfirm={() => void close()}
      onCancel={() => setAsking(false)}
    >
      {busy.current.model && <p>{t("downloads.close.body")}</p>}
      {busy.current.backend && <p>{t("downloads.close.bodyBackend")}</p>}
    </ConfirmDialog>
  );
}
