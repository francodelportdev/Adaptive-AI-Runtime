import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, type LucideIcon, Minus, Square, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { IS_MAC } from "../lib/platform";
import { LogoIcon } from "./icons";

// Tauri handles dragging and double-click through the drag region attribute
export function TitleBar() {
  const { t } = useTranslation();

  return (
    <header
      data-tauri-drag-region="deep"
      className={`flex h-9 shrink-0 items-center justify-between border-b border-border bg-sidebar select-none ${
        IS_MAC ? "pl-20" : "pl-3.5"
      }`}
    >
      <div className="flex min-w-0 items-center gap-2.5">
        <LogoIcon />
        <span className="truncate font-heading text-ui font-semibold tracking-tight">{t("app.name")}</span>
      </div>
      {!IS_MAC && <WindowButtons />}
    </header>
  );
}

function WindowButtons() {
  const { t } = useTranslation();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const appWindow = getCurrentWindow();
    const update = () => void appWindow.isMaximized().then(setMaximized);
    update();
    const unlisten = appWindow.onResized(update);
    return () => void unlisten.then((stop) => stop());
  }, []);

  return (
    <div className="flex h-full shrink-0">
      <WindowButton label={t("window.minimize")} icon={Minus} onClick={() => getCurrentWindow().minimize()} />
      <WindowButton
        label={t(maximized ? "window.restore" : "window.maximize")}
        // Mirrored, the copy icon is the usual sign for restoring a window
        icon={maximized ? Copy : Square}
        iconClassName={maximized ? "size-3.5 -scale-x-100" : "size-3"}
        onClick={() => getCurrentWindow().toggleMaximize()}
      />
      <WindowButton label={t("window.close")} icon={X} danger onClick={() => getCurrentWindow().close()} />
    </div>
  );
}

interface WindowButtonProps {
  label: string;
  icon: LucideIcon;
  iconClassName?: string;
  danger?: boolean;
  onClick: () => Promise<void>;
}

function WindowButton({ label, icon: Icon, iconClassName = "size-4", danger = false, onClick }: WindowButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={() => void onClick()}
      className={`flex h-full w-11 items-center justify-center text-muted transition-colors focus-visible:-outline-offset-2 ${
        danger ? "hover:bg-danger hover:text-on-accent" : "hover:bg-active hover:text-text"
      }`}
    >
      <Icon aria-hidden="true" className={iconClassName} />
    </button>
  );
}
