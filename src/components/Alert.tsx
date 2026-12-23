import { useTranslation } from "react-i18next";

interface AlertProps {
  message: string;
  // Raw technical message, shown as is
  detail?: string | null;
  // Hides the detail behind a toggle, for messages that already say what to do
  collapseDetail?: boolean;
  tone?: "danger" | "tight";
}

const TONES = {
  danger: "border-danger/30 bg-danger/10 text-danger",
  tight: "border-tight/30 bg-tight/10 text-tight",
} as const;

export function Alert({ message, detail, collapseDetail = false, tone = "danger" }: AlertProps) {
  const { t } = useTranslation();
  const detailText = detail && <p className="mt-1 font-mono text-xs break-words opacity-85">{detail}</p>;
  return (
    <div role="alert" className={`rounded-tile border px-4 py-3 ${TONES[tone]}`}>
      <p>{message}</p>
      {detail &&
        (collapseDetail ? (
          <details className="mt-1.5">
            <summary className="cursor-pointer text-xs opacity-85">{t("common.technicalDetail")}</summary>
            {detailText}
          </details>
        ) : (
          detailText
        ))}
    </div>
  );
}
