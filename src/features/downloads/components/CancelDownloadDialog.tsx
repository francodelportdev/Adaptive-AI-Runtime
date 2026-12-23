import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "../../../components/ConfirmDialog";

interface CancelDownloadDialogProps {
  name: string;
  // What is deleted, already formatted; null for a backend, which keeps nothing between attempts
  discarded: string | null;
  onConfirm: () => void;
  onCancel: () => void;
}

export function CancelDownloadDialog({ name, discarded, onConfirm, onCancel }: CancelDownloadDialogProps) {
  const { t } = useTranslation();
  return (
    <ConfirmDialog
      title={t("downloads.cancelConfirm.title", { name })}
      confirmLabel={t("downloads.cancelConfirm.confirm")}
      cancelLabel={t("downloads.cancelConfirm.keep")}
      busy={false}
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
      <p>
        {discarded === null
          ? t("downloads.cancelConfirm.bodyBackend")
          : t("downloads.cancelConfirm.body", { amount: discarded })}
      </p>
    </ConfirmDialog>
  );
}
