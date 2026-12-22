import { listen } from "@tauri-apps/api/event";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { invokeCommand, type PickedFile } from "../../lib/tauri";
import { type RuntimeErrorInfo, toRuntimeError } from "./errors";
import type { BackendInfo, LogLine, RuntimeStatus } from "./types";

const STATE_EVENT = "runtime-state";
const LOG_EVENT = "runtime-log";
// Mirrors the Rust ring buffer size
const MAX_LOG_LINES = 500;

export type BackendState =
  | { status: "checking" }
  | { status: "found"; info: BackendInfo }
  | { status: "missing"; error: RuntimeErrorInfo };

interface RuntimeContextValue {
  status: RuntimeStatus;
  // Loading counts too: the process already uses the CPU and memory
  modelLoaded: boolean;
  logs: LogLine[];
  backend: BackendState;
  // Set in Settings; overrides managed backends even when it does not work
  customPath: string | null;
  refreshBackend: () => void;
  setBackendPath: (file: PickedFile | null) => Promise<RuntimeErrorInfo | null>;
  start: (modelPath: string, contextSize: number) => Promise<RuntimeErrorInfo | null>;
  stop: () => Promise<void>;
}

const INITIAL_STATUS: RuntimeStatus = { state: "stopped", model: null, port: null, error: null };

const RuntimeContext = createContext<RuntimeContextValue | null>(null);

export function RuntimeProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<RuntimeStatus>(INITIAL_STATUS);
  const [logs, setLogs] = useState<LogLine[]>([]);
  const [backend, setBackend] = useState<BackendState>({ status: "checking" });

  const [customPath, setCustomPath] = useState<string | null>(null);

  const refreshBackend = useCallback(() => {
    void invokeCommand("get_custom_backend_path").then(setCustomPath);
    setBackend({ status: "checking" });
    invokeCommand("get_backend")
      .then((info) => setBackend({ status: "found", info }))
      .catch((err: unknown) => setBackend({ status: "missing", error: toRuntimeError(err) }));
  }, []);

  useEffect(() => {
    refreshBackend();
    void invokeCommand("get_runtime_status").then(setStatus);
    void invokeCommand("get_runtime_logs").then(setLogs);

    const unlistenState = listen<RuntimeStatus>(STATE_EVENT, (event) => setStatus(event.payload));
    const unlistenLog = listen<LogLine>(LOG_EVENT, (event) =>
      setLogs((lines) => [...lines, event.payload].slice(-MAX_LOG_LINES)),
    );
    return () => {
      void unlistenState.then((unlisten) => unlisten());
      void unlistenLog.then((unlisten) => unlisten());
    };
  }, [refreshBackend]);

  const setBackendPath = useCallback(async (file: PickedFile | null) => {
    try {
      const info = await invokeCommand("set_backend_path", { fileId: file?.id ?? null });
      setBackend({ status: "found", info });
      setCustomPath(file?.path ?? null);
      return null;
    } catch (err: unknown) {
      const error = toRuntimeError(err);
      // A rejected custom path is not saved, so the previous backend still applies
      if (file === null) {
        setBackend({ status: "missing", error });
        setCustomPath(await invokeCommand("get_custom_backend_path"));
      }
      return error;
    }
  }, []);

  const start = useCallback(async (modelPath: string, contextSize: number) => {
    setLogs([]);
    try {
      setStatus(await invokeCommand("start_runtime", { modelPath, contextSize }));
      return null;
    } catch (err: unknown) {
      return toRuntimeError(err);
    }
  }, []);

  const stop = useCallback(async () => {
    setStatus(await invokeCommand("stop_runtime"));
  }, []);

  const modelLoaded = status.state !== "stopped" && status.state !== "error";
  const value = useMemo(
    () => ({ status, modelLoaded, logs, backend, customPath, refreshBackend, setBackendPath, start, stop }),
    [status, modelLoaded, logs, backend, customPath, refreshBackend, setBackendPath, start, stop],
  );
  return <RuntimeContext.Provider value={value}>{children}</RuntimeContext.Provider>;
}

export function useRuntime(): RuntimeContextValue {
  const context = useContext(RuntimeContext);
  if (!context) throw new Error("useRuntime must be used inside RuntimeProvider");
  return context;
}
