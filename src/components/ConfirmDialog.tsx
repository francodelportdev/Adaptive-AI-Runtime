import { type ReactNode, useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./Button";

interface ConfirmDialogProps {
  title: string;
  confirmLabel: string;
  // "Cancel" by default; set when the action itself is a cancel, so the two buttons differ
  cancelLabel?: string;
  busy: boolean;
  children: ReactNode;
  onConfirm: () => void;
  onCancel: () => void;
}

// Mounted only while it is open. The native dialog traps focus and closes with Escape
export function ConfirmDialog({
  title,
  confirmLabel,
  cancelLabel,
  busy,
  children,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onCancel();
      }}
      className="m-auto w-110 max-w-[calc(100vw-3rem)] rounded-card border border-border-strong bg-panel px-6 py-5 text-ui text-text backdrop:bg-bg/70"
    >
      <div className="flex flex-col gap-4">
        <h2 id={titleId} className="font-heading text-lg font-semibold break-words">
          {title}
        </h2>
        <div className="flex flex-col gap-2 text-text-soft">{children}</div>
        <div className="flex justify-end gap-2.5">
          {/* First, so it gets the initial focus */}
          <Button disabled={busy} onClick={onCancel}>
            {cancelLabel ?? t("common.cancel")}
          </Button>
          <Button danger disabled={busy} onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </div>
      </div>
    </dialog>
  );
}
