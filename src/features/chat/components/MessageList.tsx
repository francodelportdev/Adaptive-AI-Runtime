import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { ChatMessage } from "../ChatProvider";

export function MessageList({ messages }: { messages: ChatMessage[] }) {
  const { t } = useTranslation();
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [messages]);

  if (messages.length === 0) {
    return <p className="py-10 text-center text-muted">{t("chat.empty")}</p>;
  }

  return (
    <div className="flex flex-col gap-5.5">
      {messages.map((message) =>
        message.role === "user" ? (
          <p
            key={message.id}
            className="max-w-[70%] self-end rounded-card rounded-br-sm bg-weights/14 px-4 py-2.5 text-sm break-words whitespace-pre-wrap"
          >
            {message.content}
          </p>
        ) : (
          <AssistantMessage key={message.id} message={message} />
        ),
      )}
      <div ref={end} />
    </div>
  );
}

function AssistantMessage({ message }: { message: ChatMessage }) {
  const { t, i18n } = useTranslation();
  const { timings } = message;
  const number = (value: number) =>
    new Intl.NumberFormat(i18n.resolvedLanguage, { maximumFractionDigits: 1 }).format(value);

  return (
    <div className="flex max-w-[78%] flex-col gap-2">
      <p className="text-sm leading-relaxed break-words whitespace-pre-wrap">
        {message.content}
        {message.status === "streaming" && (
          <span
            aria-hidden="true"
            className="ml-1 inline-block h-[15px] w-[7px] animate-pulse bg-accent align-[-2px]"
          />
        )}
      </p>
      {message.status === "streaming" && (
        <p className="tabular-nums text-label text-accent">{t("chat.generating")}</p>
      )}
      {message.status === "cancelled" && <p className="text-xs text-tight">{t("chat.cancelled")}</p>}
      {message.status === "error" && message.error && (
        <p role="alert" className="text-xs text-danger">
          {t(`runtime.errors.${message.error.kind}`)}
        </p>
      )}
      {timings && (
        <p className="flex flex-wrap gap-x-3.5 tabular-nums text-label text-muted">
          <span>{t("chat.timings.prompt", { value: number(timings.promptTokensPerSecond) })}</span>
          <span>{t("chat.timings.generation", { value: number(timings.generatedTokensPerSecond) })}</span>
          <span>{t("chat.timings.tokens", { value: number(timings.generatedTokens) })}</span>
        </p>
      )}
    </div>
  );
}
