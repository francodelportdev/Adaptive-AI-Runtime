import { getCurrentWindow } from "@tauri-apps/api/window";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { X } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/Button";

// Success notices close by themselves, later when they offer an action; failures stay until read
const SUCCESS_TIMEOUT_MS = 8000;
const ACTION_TIMEOUT_MS = 20000;

export interface AppNotification {
  tone: "success" | "error";
  title: string;
  body?: string;
  action?: { label: string; run: () => void };
  // A newer notice with the same tag replaces this one, e.g. a download's failure by its success
  tag?: string;
}

interface Shown extends AppNotification {
  key: number;
}

interface NotificationsContextValue {
  notify: (notification: AppNotification) => void;
  // Closes the notices with this tag, once what they reported no longer holds
  dismissTag: (tag: string) => void;
}

const NotificationsContext = createContext<NotificationsContextValue | null>(null);

// The system notification is only for a user who is looking elsewhere
async function notifySystem({ title, body }: AppNotification) {
  try {
    if (await getCurrentWindow().isFocused()) return;
    const granted = (await isPermissionGranted()) || (await requestPermission()) === "granted";
    if (granted) sendNotification({ title, body });
  } catch {
    // The in-app notice is already showing, so a missing notification daemon costs nothing
  }
}

export function NotificationsProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const [shown, setShown] = useState<Shown[]>([]);
  const nextKey = useRef(0);

  const dismiss = useCallback((key: number) => setShown((list) => list.filter((n) => n.key !== key)), []);
  const notify = useCallback((notification: AppNotification) => {
    nextKey.current += 1;
    const key = nextKey.current;
    setShown((list) => [
      ...list.filter((n) => notification.tag === undefined || n.tag !== notification.tag),
      { ...notification, key },
    ]);
    void notifySystem(notification);
  }, []);

  const dismissTag = useCallback((tag: string) => setShown((list) => list.filter((n) => n.tag !== tag)), []);
  const value = useMemo(() => ({ notify, dismissTag }), [notify, dismissTag]);
  return (
    <NotificationsContext.Provider value={value}>
      {children}
      <ol aria-label={t("notifications.label")} className="pointer-events-none fixed right-5 bottom-5 z-40 flex w-90 flex-col gap-2.5">
        {shown.map((notification) => (
          <Toast key={notification.key} notification={notification} onDismiss={() => dismiss(notification.key)} />
        ))}
      </ol>
    </NotificationsContext.Provider>
  );
}

function Toast({ notification, onDismiss }: { notification: Shown; onDismiss: () => void }) {
  const { t } = useTranslation();
  const { tone, title, body, action } = notification;
  const hasAction = action !== undefined;

  useEffect(() => {
    if (tone !== "success") return;
    const timer = window.setTimeout(onDismiss, hasAction ? ACTION_TIMEOUT_MS : SUCCESS_TIMEOUT_MS);
    return () => window.clearTimeout(timer);
  }, [tone, hasAction, onDismiss]);

  return (
    <li
      role={tone === "error" ? "alert" : "status"}
      className={`pointer-events-auto flex flex-col gap-2.5 rounded-card border bg-panel px-4 py-3.5 shadow-lg ${
        tone === "error" ? "border-danger/40" : "border-accent/40"
      }`}
    >
      <div className="flex items-start gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <p className={`font-medium ${tone === "error" ? "text-danger" : "text-accent"}`}>{title}</p>
          {body && <p className="text-text-soft break-words">{body}</p>}
        </div>
        <button
          type="button"
          aria-label={t("notifications.dismiss")}
          onClick={onDismiss}
          className="rounded-control p-1 text-muted transition-colors hover:bg-active/60 hover:text-text"
        >
          <X aria-hidden="true" className="size-4" />
        </button>
      </div>
      {action && (
        <div>
          <Button
            primary
            onClick={() => {
              onDismiss();
              action.run();
            }}
          >
            {action.label}
          </Button>
        </div>
      )}
    </li>
  );
}

export function useNotifications(): NotificationsContextValue {
  const value = useContext(NotificationsContext);
  if (!value) throw new Error("useNotifications must be used inside NotificationsProvider");
  return value;
}
