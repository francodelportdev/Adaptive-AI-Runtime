import { Plus } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../components/Alert";
import { PageBody } from "../components/PageBody";
import { PageHeader } from "../components/PageHeader";
import { SectionLabel } from "../components/SectionLabel";
import { NoBackendNotice } from "../features/backends/components/NoBackendNotice";
import { DownloadsPanel } from "../features/hf/components/DownloadsPanel";
import { RepoDetail } from "../features/hf/components/RepoDetail";
import { SearchPanel } from "../features/hf/components/SearchPanel";
import { LibraryList } from "../features/models/components/LibraryList";
import { OpenFileItem } from "../features/models/components/OpenFileItem";
import type { ModelEntry, ModelInfo } from "../features/models/types";
import { type Library, useLibrary } from "../features/models/useLibrary";
import { useModelAnalysis } from "../features/models/useModelAnalysis";
import { PlanPanel } from "../features/recommender/components/PlanPanel";
import { useRecommendation } from "../features/recommender/useRecommendation";
import type { ModelsTab as Tab } from "./types";

const TABS: readonly Tab[] = ["library", "discover"];

interface ModelsPageProps {
  onOpenChat: () => void;
  onOpenSettings: () => void;
  initialTab?: Tab;
  initialRepo?: string;
  // A library model to open, by id
  initialModel?: string;
}

export function ModelsPage({
  onOpenChat,
  onOpenSettings,
  initialTab = "library",
  initialRepo,
  initialModel,
}: ModelsPageProps) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<Tab>(initialRepo ? "discover" : initialTab);
  const [repo, setRepo] = useState<string | null>(initialRepo ?? null);
  const library = useLibrary();
  const analysis = useModelAnalysis();
  const tabsId = useId();

  // Opens the requested model once the library has loaded it
  const opened = useRef(false);
  const { analyzePath } = analysis;
  useEffect(() => {
    if (opened.current || !initialModel) return;
    const entry = library.models.find((m) => m.id === initialModel);
    if (!entry) return;
    opened.current = true;
    void analyzePath(entry.path);
  }, [initialModel, library.models, analyzePath]);

  return (
    <>
      <PageHeader title={t("nav.models")} />
<<<<<<< HEAD
      <PageBody scroll={tab === "library"}>
=======
      <PageBody>
        <NoBackendNotice onOpenSettings={onOpenSettings} />
>>>>>>> fix/first-run-downloads
        <div role="tablist" aria-label={t("models.tabs.label")} className="flex gap-1 border-b border-border">
          {TABS.map((id) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`${tabsId}-${id}`}
              aria-selected={tab === id}
              aria-controls={`${tabsId}-${id}-panel`}
              onClick={() => setTab(id)}
              className={`-mb-px border-b-2 px-3.5 py-2 text-ui font-medium transition-colors ${
                tab === id ? "border-accent text-text" : "border-transparent text-muted hover:text-text"
              }`}
            >
              {t(`models.tabs.${id}`)}
            </button>
          ))}
        </div>
        <div
          role="tabpanel"
          id={`${tabsId}-${tab}-panel`}
          aria-labelledby={`${tabsId}-${tab}`}
          className="flex min-h-0 flex-1 flex-col gap-4"
        >
          {tab === "library" ? (
            <LibraryTab library={library} analysis={analysis} onOpenChat={onOpenChat} />
          ) : (
            <DiscoverTab repo={repo} onSelect={setRepo} library={library.models} />
          )}
        </div>
      </PageBody>
    </>
  );
}

interface DiscoverTabProps {
  repo: string | null;
  onSelect: (repo: string) => void;
  library: ModelEntry[];
}

function DiscoverTab({ repo, onSelect, library }: DiscoverTabProps) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-0 flex-1 gap-6">
      <SearchPanel selected={repo} onSelect={onSelect} />
<<<<<<< HEAD
      {/* Scrolls on its own, so the details stay in view while the list moves */}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-4 overflow-y-auto">
        <DownloadsPanel onShowLibrary={onShowLibrary} />
=======
      <div className="flex min-w-0 flex-1 flex-col gap-4">
        <DownloadsPanel />
>>>>>>> fix/first-run-downloads
        <section
          aria-label={t("hf.detail")}
          className="flex min-w-0 flex-1 flex-col gap-4 rounded-card border border-border bg-panel px-6 py-5.5"
        >
          {repo ? (
            <RepoDetail key={repo} repo={repo} library={library} />
          ) : (
            // Top-aligned: the suggestions beside it can make this panel taller than the window
            <div className="flex justify-center pt-24 text-center text-muted">
              <p>{t("hf.empty")}</p>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}

interface LibraryTabProps {
  library: Library;
  analysis: ReturnType<typeof useModelAnalysis>;
  onOpenChat: () => void;
}

function LibraryTab({ library, analysis, onOpenChat }: LibraryTabProps) {
  const { t } = useTranslation();
  const { data, loading, error, selectAndAnalyze, analyzePath, clear } = analysis;
  const openPath = data?.info.filePath ?? null;

  const openButton = (
    <button
      type="button"
      onClick={() => void selectAndAnalyze()}
      disabled={loading}
      className="flex items-center justify-center gap-2 rounded-tile border border-dashed border-border-strong p-3 text-text-soft transition-colors hover:bg-panel hover:text-text disabled:cursor-not-allowed disabled:opacity-50"
    >
      <Plus aria-hidden="true" className="size-3.5 shrink-0" />
      {t(data ? "models.openAnother" : "models.open")}
    </button>
  );
  const list = (
    <LibraryList
      library={library}
      selectedPath={openPath}
      disabled={loading}
      onSelect={(entry) => void analyzePath(entry.path)}
      // A registered file still exists, so it can stay open
      onRemoved={(entry) => {
        if (entry.path === openPath && entry.source === "library") clear();
      }}
    />
  );

  return (
    <>
      {error && <Alert message={t(`models.errors.${error.kind}`)} detail={error.message} />}
      {data && !loading ? (
        <ModelWorkspace
          key={data.info.filePath}
          model={data.info}
          inLibrary={library.models.some((m) => m.path === openPath)}
          onOpenChat={onOpenChat}
        >
          {list}
          {openButton}
        </ModelWorkspace>
      ) : (
        <div className="flex flex-1 gap-6">
          <ModelColumn>
            {list}
            {openButton}
          </ModelColumn>
          <div className="flex flex-1 items-center justify-center rounded-card border border-border bg-panel p-6 text-muted">
            <p role="status">{t(loading ? "models.analyzing" : library.models.length > 0 ? "models.pick" : "models.empty")}</p>
          </div>
        </div>
      )}
    </>
  );
}

interface ModelWorkspaceProps {
  model: ModelInfo;
  inLibrary: boolean;
  children: ReactNode;
  onOpenChat: () => void;
}

function ModelWorkspace({ model, inLibrary, children, onOpenChat }: ModelWorkspaceProps) {
  const recommendation = useRecommendation(model.filePath);

  return (
    <div className="flex flex-1 gap-6">
      <ModelColumn>
        {!inLibrary && <OpenFileItem model={model} plan={recommendation.recommended} />}
        {children}
      </ModelColumn>
      <PlanPanel model={model} recommendation={recommendation} onRunStarted={onOpenChat} />
    </div>
  );
}

function ModelColumn({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <section aria-label={t("models.library")} className="flex w-64 shrink-0 flex-col gap-2.5 xl:w-76">
      <SectionLabel>{t("models.library")}</SectionLabel>
      {children}
    </section>
  );
}

