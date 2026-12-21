import { useState } from "react";
import { Sidebar } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { useSidebarCollapsed } from "./components/useSidebarCollapsed";
import { BackendsProvider } from "./features/backends/BackendsProvider";
import { BenchmarkProvider } from "./features/benchmark/BenchmarkProvider";
import { ChatProvider } from "./features/chat/ChatProvider";
import { DownloadsProvider } from "./features/hf/DownloadsProvider";
import { RuntimeStatusCard } from "./features/runtime/components/RuntimeStatusCard";
import { RuntimeProvider } from "./features/runtime/RuntimeProvider";
import { ChatPage } from "./pages/ChatPage";
import { HardwarePage } from "./pages/HardwarePage";
import { ModelsPage } from "./pages/ModelsPage";
import { PlaceholderPage } from "./pages/PlaceholderPage";
import { SettingsPage } from "./pages/SettingsPage";
import type { PageId } from "./pages/types";

function App() {
  const [activePage, setActivePage] = useState<PageId>("dashboard");
  const { collapsed, toggle } = useSidebarCollapsed();

  return (
    <RuntimeProvider>
      <BackendsProvider>
        <BenchmarkProvider>
          <ChatProvider>
            <DownloadsProvider>
              <div className="flex h-full flex-col bg-bg text-ui text-text">
                <TitleBar />
                <div className="flex min-h-0 flex-1">
                  <Sidebar
                    activePage={activePage}
                    onNavigate={setActivePage}
                    collapsed={collapsed}
                    onToggle={toggle}
                    footer={<RuntimeStatusCard compact={collapsed} />}
                  />
                  <main className="flex min-w-0 flex-1 flex-col">
                    <ActivePage page={activePage} onNavigate={setActivePage} />
                  </main>
                </div>
              </div>
            </DownloadsProvider>
          </ChatProvider>
        </BenchmarkProvider>
      </BackendsProvider>
    </RuntimeProvider>
  );
}

export default App;

function ActivePage({ page, onNavigate }: { page: PageId; onNavigate: (page: PageId) => void }) {
  switch (page) {
    case "hardware":
      return <HardwarePage />;
    case "models":
      return <ModelsPage onOpenChat={() => onNavigate("chat")} />;
    case "chat":
      return <ChatPage />;
    case "settings":
      return <SettingsPage />;
    default:
      return <PlaceholderPage page={page} />;
  }
}
