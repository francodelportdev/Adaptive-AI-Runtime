import { useState } from "react";
import { Sidebar } from "./components/Sidebar";
import { BackendsProvider } from "./features/backends/BackendsProvider";
import { ChatProvider } from "./features/chat/ChatProvider";
import { RuntimeProvider } from "./features/runtime/RuntimeProvider";
import { ChatPage } from "./pages/ChatPage";
import { HardwarePage } from "./pages/HardwarePage";
import { ModelsPage } from "./pages/ModelsPage";
import { PlaceholderPage } from "./pages/PlaceholderPage";
import { SettingsPage } from "./pages/SettingsPage";
import type { PageId } from "./pages/types";

function App() {
  const [activePage, setActivePage] = useState<PageId>("dashboard");

  return (
    <RuntimeProvider>
      <BackendsProvider>
        <ChatProvider>
          <div className="flex h-full bg-neutral-950 text-neutral-100">
            <Sidebar activePage={activePage} onNavigate={setActivePage} />
            <main className="min-w-0 flex-1 overflow-y-auto px-10 py-8">
              <ActivePage page={activePage} onNavigate={setActivePage} />
            </main>
          </div>
        </ChatProvider>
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
