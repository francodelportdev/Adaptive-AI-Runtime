import { useCallback, useEffect, useRef, useState } from "react";

const RESET_MS = 2000;

// Remembers which value was copied last, so its button can confirm it for a moment
export function useClipboard() {
  const [copied, setCopied] = useState<{ key: string; ok: boolean } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = useCallback(async (key: string, text: string) => {
    let ok = true;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      ok = false;
    }
    setCopied({ key, ok });
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(null), RESET_MS);
  }, []);

  return { copied, copy };
}
