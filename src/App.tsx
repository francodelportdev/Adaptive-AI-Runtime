import { useState } from "react";
import { Sidebar } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { useSidebarCollapsed } from "./components/useSidebarCollapsed";
import { BackendsProvider } from "./features/backends/BackendsProvider";
import { BenchmarkProvider } from "./features/benchmark/BenchmarkProvider";
import { ChatProvider } from "./features/chat/ChatProvider";
import { CloseGuard } from "./features/downloads/components/CloseGuard";
import { DownloadIndicator } from "./features/downloads/components/DownloadIndicator";
import { DownloadsProvider } from "./features/hf/DownloadsProvider";
import { NotificationsProvider } from "./features/notifications/NotificationsProvider";
import { RuntimeStatusCard } from "./features/runtime/components/RuntimeStatusCard";
import { RuntimeProvider } from "./features/runtime/RuntimeProvider";
import { ChatPage } from "./pages/ChatPage";
import { HardwarePage } from "./pages/HardwarePage";
import { ModelsPage } from "./pages/ModelsPage";
import { DashboardPage } from "./pages/DashboardPage";
import { SettingsPage } from "./pages/SettingsPage";
import type { NavTarget } from "./pages/types";

function App() {
  const [target, setTarget] = useState<NavTarget>({ page: "dashboard" });
  // Remounts the page on every navigation, so a link opens the section it names
  const [visit, setVisit] = useState(0);
  const navigate = (next: NavTarget) => {
    setTarget(next);
    setVisit((n) => n + 1);
  };
  const { collapsed, toggle } = useSidebarCollapsed();

  return (
    <NotificationsProvider>
      <RuntimeProvider>
        <BackendsProvider>
          <BenchmarkProvider>
            <ChatProvider>
              <DownloadsProvider onOpenModel={(model) => navigate({ page: "models", tab: "library", model })}>
                <CloseGuard />
                <div className="flex h-full flex-col bg-bg text-ui text-text">
                  <TitleBar />
                  <div className="flex min-h-0 flex-1">
                    <Sidebar
                      activePage={target.page}
                      onNavigate={(page) => navigate({ page } as NavTarget)}
                      collapsed={collapsed}
                      onToggle={toggle}
                      downloads={<DownloadIndicator collapsed={collapsed} />}
                      footer={<RuntimeStatusCard compact={collapsed} />}
                    />
                    <main className="flex min-w-0 flex-1 flex-col">
                      <ActivePage key={visit} target={target} onNavigate={navigate} />
                    </main>
                  </div>
                </div>
              </DownloadsProvider>
            </ChatProvider>
          </BenchmarkProvider>
        </BackendsProvider>
      </RuntimeProvider>
    </NotificationsProvider>
  );
}

export default App;

function ActivePage({ target, onNavigate }: { target: NavTarget; onNavigate: (target: NavTarget) => void }) {
  switch (target.page) {
    case "hardware":
      return <HardwarePage />;
    case "models":
      return (
        <ModelsPage
          initialTab={target.tab}
          initialRepo={target.repo}
          initialModel={target.model}
          onOpenChat={() => onNavigate({ page: "chat" })}
          onOpenSettings={() => onNavigate({ page: "settings", section: "backends" })}
        />
      );
    case "chat":
      return <ChatPage onOpenSettings={() => onNavigate({ page: "settings", section: "backends" })} />;
    case "settings":
      return <SettingsPage initialSection={target.section} />;
    case "dashboard":
      return <DashboardPage onNavigate={onNavigate} />;
  }
}
