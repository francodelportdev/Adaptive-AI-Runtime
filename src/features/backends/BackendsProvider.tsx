import { listen } from "@tauri-apps/api/event";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { getErrorMessage, invokeCommand } from "../../lib/tauri";
import { useNotifications } from "../notifications/NotificationsProvider";
import { UnverifiedInstallDialog } from "./components/UnverifiedInstallDialog";
import { useRuntime } from "../runtime/RuntimeProvider";
import { variantLabel } from "./variantLabel";
import {
  BACKEND_ERROR_KINDS,
  type BackendCatalog,
  type BackendErrorInfo,
  type BackendRegistry,
  type InstallProgress,
} from "./types";

const INSTALL_EVENT = "backend-install";

interface BackendsContextValue {
  catalog: BackendCatalog | null;
  catalogError: BackendErrorInfo | null;
  checking: boolean;
  registry: BackendRegistry;
  // Variant being installed, if any
  installing: string | null;
  progress: InstallProgress | null;
  error: BackendErrorInfo | null;
  loadCatalog: (refresh: boolean) => Promise<void>;
  // Without `activate` the backend in use stays the same; null when it failed
  install: (variant: string, activate: boolean) => Promise<BackendRegistry | null>;
  cancelInstall: () => void;
  setActive: (id: string) => Promise<void>;
  uninstall: (id: string) => Promise<void>;
}

const BackendsContext = createContext<BackendsContextValue | null>(null);

function toBackendError(error: unknown): BackendErrorInfo {
  const kind =
    typeof error === "object" && error !== null && "kind" in error
      ? BACKEND_ERROR_KINDS.find((k) => k === error.kind)
      : undefined;
  return { kind: kind ?? "unknown", message: getErrorMessage(error) };
}

// Lives above the pages so an install keeps reporting while the user navigates
export function BackendsProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const { notify, dismissTag } = useNotifications();
  const { refreshBackend } = useRuntime();
  const [catalog, setCatalog] = useState<BackendCatalog | null>(null);
  const [catalogError, setCatalogError] = useState<BackendErrorInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [registry, setRegistry] = useState<BackendRegistry>({ active: null, previous: null, installed: [] });
  const [installing, setInstalling] = useState<string | null>(null);
  const [progress, setProgress] = useState<InstallProgress | null>(null);
  const [error, setError] = useState<BackendErrorInfo | null>(null);

  useEffect(() => {
    invokeCommand("get_installed_backends")
      .then(setRegistry)
      .catch((err: unknown) => setError(toBackendError(err)));
    const unlisten = listen<InstallProgress>(INSTALL_EVENT, (event) => setProgress(event.payload));
    return () => void unlisten.then((stop) => stop());
  }, []);

  const loadCatalog = useCallback(async (refresh: boolean) => {
    setChecking(true);
    setCatalogError(null);
    try {
      setCatalog(await invokeCommand("get_backend_catalog", { refresh }));
    } catch (err: unknown) {
      setCatalogError(toBackendError(err));
    } finally {
      setChecking(false);
    }
  }, []);

  const change = useCallback(
    async (request: () => Promise<BackendRegistry>) => {
      setError(null);
      try {
        const updated = await request();
        setRegistry(updated);
        refreshBackend();
        return updated;
      } catch (err: unknown) {
        setError(toBackendError(err));
        return null;
      }
    },
    [refreshBackend],
  );

  // Set while the user decides whether to install a build that cannot be verified
  const [pendingUnverified, setPendingUnverified] = useState<{
    variant: string;
    decide: (confirmed: boolean) => void;
  } | null>(null);

  // The retry in a failure notice calls the install that is current when it is clicked
  const installRef = useRef<(variant: string, activate: boolean) => Promise<BackendRegistry | null>>(
    async () => null,
  );
  const install = useCallback(
    async (variant: string, activate: boolean) => {
      const verifiable = catalog?.variants.find((v) => v.id === variant)?.hasChecksum ?? false;
      let allowUnverified = false;
      if (!verifiable) {
        allowUnverified = await new Promise<boolean>((decide) => setPendingUnverified({ variant, decide }));
        setPendingUnverified(null);
        if (!allowUnverified) return null;
      }
      setInstalling(variant);
      setProgress(null);
      setError(null);
      const name = variantLabel(variant);
      const tag = `backend:${variant}`;
      dismissTag(tag);
      try {
        const updated = await invokeCommand("install_backend", { variant, activate, allowUnverified });
        setRegistry(updated);
        refreshBackend();
        notify({
          tone: "success",
          title: t("downloads.notify.backendDoneTitle"),
          body: t("downloads.notify.backendDoneBody", { variant: name }),
          tag,
        });
        return updated;
      } catch (err: unknown) {
        const failure = toBackendError(err);
        setError(failure);
        if (failure.kind !== "cancelled") {
          notify({
            tone: "error",
            title: t("downloads.notify.backendFailedTitle", { variant: name }),
            body: t(`backends.errors.${failure.kind}`),
            action: { label: t("downloads.retry"), run: () => void installRef.current(variant, activate) },
            tag,
          });
        }
        return null;
      } finally {
        setInstalling(null);
      }
    },
    [catalog, dismissTag, notify, refreshBackend, t],
  );
  installRef.current = install;
  const cancelInstall = useCallback(() => void invokeCommand("cancel_backend_install"), []);
  const setActive = useCallback(
    async (id: string) => void (await change(() => invokeCommand("set_active_backend", { id }))),
    [change],
  );
  const uninstall = useCallback(
    async (id: string) => void (await change(() => invokeCommand("uninstall_backend", { id }))),
    [change],
  );

  const value = useMemo(
    () => ({
      catalog,
      catalogError,
      checking,
      registry,
      installing,
      progress,
      error,
      loadCatalog,
      install,
      cancelInstall,
      setActive,
      uninstall,
    }),
    [
      catalog,
      catalogError,
      checking,
      registry,
      installing,
      progress,
      error,
      loadCatalog,
      install,
      cancelInstall,
      setActive,
      uninstall,
    ],
  );
  return (
    <BackendsContext.Provider value={value}>
      {children}
      {pendingUnverified && (
        <UnverifiedInstallDialog
          variant={pendingUnverified.variant}
          onConfirm={() => pendingUnverified.decide(true)}
          onCancel={() => pendingUnverified.decide(false)}
        />
      )}
    </BackendsContext.Provider>
  );
}

export function useBackends(): BackendsContextValue {
  const context = useContext(BackendsContext);
  if (!context) throw new Error("useBackends must be used inside BackendsProvider");
  return context;
}
