import { useCallback, useEffect, useRef, useState } from "react";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import type { HardwareInfo } from "./types";

interface HardwareInfoState {
  data: HardwareInfo | null;
  detectedAt: Date | null;
  loading: boolean;
  // null message means the error had no readable text
  error: { message: string | null } | null;
  refresh: () => void;
}

export function useHardwareInfo(): HardwareInfoState {
  const [data, setData] = useState<HardwareInfo | null>(null);
  const [detectedAt, setDetectedAt] = useState<Date | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<HardwareInfoState["error"]>(null);
  const requestId = useRef(0);

  const refresh = useCallback(() => {
    const id = ++requestId.current;
    setLoading(true);
    setError(null);
    invokeCommand("get_hardware_info")
      .then((info) => {
        if (id !== requestId.current) return;
        setData(info);
        setDetectedAt(new Date());
      })
      .catch((err: unknown) => {
        if (id === requestId.current) setError({ message: getErrorMessage(err) });
      })
      .finally(() => {
        if (id === requestId.current) setLoading(false);
      });
  }, []);

  useEffect(() => {
    refresh();
    return () => {
      // Ignore responses that arrive after unmount
      requestId.current += 1;
    };
  }, [refresh]);

  return { data, detectedAt, loading, error, refresh };
}
