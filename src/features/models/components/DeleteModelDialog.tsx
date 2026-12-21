import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "../../../components/ConfirmDialog";
import { formatBytes } from "../../../lib/format";
import type { ModelEntry } from "../types";

interface DeleteModelDialogProps {
  model: ModelEntry;
  name: string;
  onConfirm: () => Promise<void>;
  onCancel: () => void;
}

export function DeleteModelDialog({ model, name, onConfirm, onCancel }: DeleteModelDialogProps) {
  const { t, i18n } = useTranslation();
  const [busy, setBusy] = useState(false);
  const external = model.source === "external";
  const size = formatBytes(model.sizeBytes ?? 0, i18n.resolvedLanguage ?? i18n.language);

  return (
    <ConfirmDialog
      title={t(external ? "models.delete.removeTitle" : "models.delete.deleteTitle", { name })}
      confirmLabel={t(external ? "models.delete.remove" : "models.delete.confirm", { size })}
      busy={busy}
      onConfirm={() => {
        setBusy(true);
        void onConfirm();
      }}
      onCancel={onCancel}
    >
      <p>{external ? t("models.delete.removeBody") : t("models.delete.deleteBody", { size })}</p>
      <p className="font-mono text-xs break-all text-muted">{model.path}</p>
    </ConfirmDialog>
  );
}
