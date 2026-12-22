import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "../../../components/ConfirmDialog";
import { variantLabel } from "../variantLabel";

interface UnverifiedInstallDialogProps {
  variant: string;
  onConfirm: () => void;
  onCancel: () => void;
}

export function UnverifiedInstallDialog({ variant, onConfirm, onCancel }: UnverifiedInstallDialogProps) {
  const { t } = useTranslation();
  return (
    <ConfirmDialog
      title={t("backends.unverifiedConfirm.title")}
      confirmLabel={t("backends.unverifiedConfirm.confirm")}
      busy={false}
      onConfirm={onConfirm}
      onCancel={onCancel}
    >
      <p>{t("backends.unverifiedConfirm.body", { variant: variantLabel(variant) })}</p>
      <p>{t("backends.unverifiedConfirm.badge")}</p>
    </ConfirmDialog>
  );
}
