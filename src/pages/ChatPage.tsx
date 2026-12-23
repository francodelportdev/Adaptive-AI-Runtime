import { type SyntheticEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../components/Alert";
import { Button } from "../components/Button";
import { PageHeader } from "../components/PageHeader";
import { NoBackendNotice } from "../features/backends/components/NoBackendNotice";
import { useChat } from "../features/chat/ChatProvider";
import { MessageList } from "../features/chat/components/MessageList";
import { SessionPanel } from "../features/chat/components/SessionPanel";
import { useRuntime } from "../features/runtime/RuntimeProvider";

export function ChatPage({ onOpenSettings }: { onOpenSettings: () => void }) {
  const { t, i18n } = useTranslation();
  const { status, stop } = useRuntime();
  const { messages, generating, send, cancel, clear } = useChat();
  const [input, setInput] = useState("");
  const ready = status.state === "ready";
  const running = status.state !== "stopped" && status.state !== "error";
  const number = (value: number) => new Intl.NumberFormat(i18n.resolvedLanguage).format(value);

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const text = input.trim();
    if (!text || !ready || generating) return;
    send(text);
    setInput("");
  };

  return (
    <>
      <PageHeader
        title={status.model?.name ?? t("nav.chat")}
        meta={
          status.model
            ? t("chat.contextMeta", { value: number(status.model.contextSize) })
            : t("chat.noModel")
        }
      >
        <Button onClick={clear} disabled={generating || messages.length === 0}>
          {t("chat.new")}
        </Button>
        <Button danger onClick={() => void stop()} disabled={!running}>
          {t("chat.stop")}
        </Button>
      </PageHeader>

      <div className="flex min-h-0 flex-1">
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-10 py-7">
            <NoBackendNotice onOpenSettings={onOpenSettings} />
            {status.error && (
              <Alert message={t(`runtime.errors.${status.error.kind}`)} detail={status.error.message} />
            )}
            <MessageList messages={messages} />
          </div>

          <form onSubmit={submit} className="px-10 pb-6">
            <div className="flex items-end gap-2.5 rounded-card border border-border-strong bg-panel py-2.5 pr-2.5 pl-4 has-[textarea:focus-visible]:outline-2 has-[textarea:focus-visible]:outline-accent">
              <textarea
                aria-label={t("chat.message")}
                value={input}
                onChange={(e) => setInput(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.shiftKey) submit(e);
                }}
                rows={2}
                disabled={!ready}
                placeholder={ready ? t("chat.placeholder") : t("chat.placeholderNotReady")}
                className="flex-1 resize-none py-1 text-sm leading-normal outline-none placeholder:text-muted disabled:cursor-not-allowed"
              />
              {generating ? (
                <Button large onClick={cancel}>
                  {t("chat.cancel")}
                </Button>
              ) : (
                <Button primary large type="submit" disabled={!ready || input.trim() === ""}>
                  {t("chat.send")}
                </Button>
              )}
            </div>
            <p className="mt-2 text-label text-muted">{t("chat.privacy")}</p>
          </form>
        </div>
        <SessionPanel />
      </div>
    </>
  );
}
