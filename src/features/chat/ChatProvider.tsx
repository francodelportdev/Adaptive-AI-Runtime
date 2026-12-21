import { Channel } from "@tauri-apps/api/core";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { invokeCommand } from "../../lib/tauri";
import { type RuntimeErrorInfo, toRuntimeError } from "../runtime/errors";
import { useRuntime } from "../runtime/RuntimeProvider";
import { markFirstChat } from "./firstChat";
import type { ChatEvent, ChatRole, Timings } from "../runtime/types";

export interface ChatMessage {
  id: number;
  role: ChatRole;
  content: string;
  status: "streaming" | "done" | "cancelled" | "error";
  timings: Timings | null;
  error: RuntimeErrorInfo | null;
}

interface ChatContextValue {
  messages: ChatMessage[];
  generating: boolean;
  send: (text: string) => void;
  cancel: () => void;
  clear: () => void;
}

const ChatContext = createContext<ChatContextValue | null>(null);

// Conversation lives in memory only and resets when a different model is loaded
export function ChatProvider({ children }: { children: ReactNode }) {
  const { status } = useRuntime();
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [generating, setGenerating] = useState(false);
  const nextId = useRef(1);
  const modelPath = status.model?.path ?? null;

  useEffect(() => {
    setMessages([]);
  }, [modelPath]);

  const update = (id: number, change: (message: ChatMessage) => ChatMessage) =>
    setMessages((list) => list.map((m) => (m.id === id ? change(m) : m)));

  const send = useCallback(
    (text: string) => {
      const history = messages
        .filter((m) => m.status === "done" || m.role === "user")
        .map(({ role, content }) => ({ role, content }));
      const user: ChatMessage = {
        id: nextId.current++,
        role: "user",
        content: text,
        status: "done",
        timings: null,
        error: null,
      };
      const assistantId = nextId.current++;
      setMessages((list) => [
        ...list,
        user,
        { id: assistantId, role: "assistant", content: "", status: "streaming", timings: null, error: null },
      ]);
      setGenerating(true);

      const channel = new Channel<ChatEvent>();
      channel.onmessage = (message) => {
        if (message.event === "token") {
          update(assistantId, (m) => ({ ...m, content: m.content + message.data.text }));
        } else if (message.event === "done") {
          update(assistantId, (m) => ({ ...m, status: "done", timings: message.data.timings }));
          markFirstChat();
        } else {
          update(assistantId, (m) => ({ ...m, status: "cancelled" }));
        }
      };

      invokeCommand("chat_send", { messages: [...history, { role: "user", content: text }], onEvent: channel })
        .catch((err: unknown) => {
          update(assistantId, (m) => ({ ...m, status: "error", error: toRuntimeError(err) }));
        })
        .finally(() => setGenerating(false));
    },
    [messages],
  );

  const cancel = useCallback(() => {
    void invokeCommand("cancel_chat");
  }, []);

  const clear = useCallback(() => setMessages([]), []);

  const value = useMemo(
    () => ({ messages, generating, send, cancel, clear }),
    [messages, generating, send, cancel, clear],
  );
  return <ChatContext.Provider value={value}>{children}</ChatContext.Provider>;
}

export function useChat(): ChatContextValue {
  const context = useContext(ChatContext);
  if (!context) throw new Error("useChat must be used inside ChatProvider");
  return context;
}
