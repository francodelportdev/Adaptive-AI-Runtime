import { useCallback, useEffect, useState } from "react";
import { IS_MAC } from "../lib/platform";

const STORAGE_KEY = "sidebar-collapsed";

// Ctrl+B (Cmd+B on macOS) toggles it, and the choice is remembered
export function useSidebarCollapsed(): { collapsed: boolean; toggle: () => void } {
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(STORAGE_KEY) === "true");
  const toggle = useCallback(() => setCollapsed((current) => !current), []);

  useEffect(() => localStorage.setItem(STORAGE_KEY, String(collapsed)), [collapsed]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = IS_MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      if (!modifier || event.altKey || event.shiftKey || event.repeat || event.key.toLowerCase() !== "b") return;
      event.preventDefault();
      toggle();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [toggle]);

  return { collapsed, toggle };
}
