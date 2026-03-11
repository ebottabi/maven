import { useState, useEffect, useCallback } from "react";
import { useNavigate } from "react-router-dom";
import {
  Plus,
  PanelLeft,
  Sparkles,
  Send,
  Bug,
  Search,
  FileSearch,
  Globe,
  Code,
  Database,
} from "lucide-react";
import Sidebar from "../../components/sidebar/sidebar";
import {
  listConversations,
  createConversation,
  deleteConversation,
  sendMessage,
} from "../../api/client";
import type { Conversation } from "../../api/types";

// Input composer for the landing page
const LandingComposer = ({
  onSubmit,
  loading,
}: {
  onSubmit: (message: string) => void;
  loading: boolean;
}) => {
  const [message, setMessage] = useState("");

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (message.trim() && !loading) {
      onSubmit(message.trim());
      setMessage("");
    }
  };

  return (
    <form onSubmit={handleSubmit} className="w-full">
      <div
        className="relative rounded-xl overflow-hidden transition-all"
        style={{
          backgroundColor: "#ffffff",
          border: "1px solid #e5e5e5",
          boxShadow: "0 4px 12px rgba(0,0,0,0.05)",
        }}
      >
        <input
          type="text"
          value={message}
          onChange={(e) => setMessage(e.target.value)}
          placeholder="Ask Maven to debug, analyze, research, build..."
          className="w-full px-5 py-4 pr-14 text-[15px] bg-transparent outline-none"
          style={{ color: "#171717" }}
          disabled={loading}
        />
        <button
          type="submit"
          disabled={!message.trim() || loading}
          className="absolute right-3 bottom-3 w-8 h-8 flex items-center justify-center rounded-lg transition-all disabled:opacity-30"
          style={{ backgroundColor: "#171717" }}
        >
          <Send className="w-4 h-4 text-white" />
        </button>
      </div>
    </form>
  );
};

const suggestions = [
  {
    icon: Bug,
    title: "Debug code",
    desc: "Find and fix bugs in your codebase",
    prompt: "Help me debug an issue in my application",
  },
  {
    icon: Search,
    title: "Research",
    desc: "Deep research on any topic",
    prompt: "Research the latest trends and best practices for this topic",
  },
  {
    icon: Database,
    title: "Data analysis",
    desc: "Query and analyze datasets",
    prompt: "Analyze this dataset and provide insights",
  },
  {
    icon: Code,
    title: "Build feature",
    desc: "Implement new functionality",
    prompt: "Help me implement a new feature",
  },
  {
    icon: FileSearch,
    title: "Code review",
    desc: "Review and improve code quality",
    prompt: "Review this code for bugs, performance, and best practices",
  },
  {
    icon: Globe,
    title: "Web search",
    desc: "Search and synthesize information",
    prompt: "Search the web and compile information about this topic",
  },
];

const Overview = () => {
  const navigate = useNavigate();
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [loading, setLoading] = useState(false);

  const loadConversations = useCallback(async () => {
    try {
      const convs = await listConversations();
      setConversations(convs);
    } catch {
      // API not available — will show empty state
    }
  }, []);

  useEffect(() => {
    loadConversations();
  }, [loadConversations]);

  const handleNewChat = async () => {
    try {
      const conv = await createConversation();
      setConversations((prev) => [conv, ...prev]);
      navigate(`/conversation/${conv.id}`);
    } catch {
      // Fallback: navigate with temp id, conversation created on first message
      navigate(`/conversation/new`);
    }
  };

  const handleSelectChat = (chatId: string) => {
    navigate(`/conversation/${chatId}`);
  };

  const handleDeleteChat = async (id: string) => {
    try {
      await deleteConversation(id);
      setConversations((prev) => prev.filter((c) => c.id !== id));
    } catch {
      // ignore
    }
  };

  const handleStartConversation = async (initialMessage?: string) => {
    if (!initialMessage) return;
    setLoading(true);
    try {
      const conv = await createConversation();
      await sendMessage(conv.id, initialMessage);
      navigate(`/conversation/${conv.id}`);
    } catch {
      navigate(`/conversation/new`, { state: { initialMessage } });
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="h-screen flex" style={{ backgroundColor: "#fafafa" }}>
      <Sidebar
        isOpen={sidebarOpen}
        onClose={() => setSidebarOpen(false)}
        conversations={conversations}
        activePage="dashboard"
        onNewChat={handleNewChat}
        onSelectChat={handleSelectChat}
        onDeleteChat={handleDeleteChat}
      />

      <div className="flex-1 flex flex-col min-w-0 overflow-hidden">
        <header
          className="h-14 flex items-center justify-between px-6 flex-shrink-0"
          style={{
            backgroundColor: "#ffffff",
            borderBottom: "1px solid #e5e5e5",
          }}
        >
          <div className="flex items-center gap-2">
            {!sidebarOpen && (
              <>
                <button
                  onClick={() => setSidebarOpen(true)}
                  className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
                >
                  <PanelLeft className="w-5 h-5 text-zinc-500" />
                </button>
                <button
                  onClick={handleNewChat}
                  className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
                >
                  <Plus className="w-5 h-5 text-zinc-500" />
                </button>
              </>
            )}
            <div className="flex items-center gap-2 ml-2">
              <div
                className="w-8 h-8 rounded-lg flex items-center justify-center"
                style={{ backgroundColor: "#171717" }}
              >
                <Sparkles className="w-4 h-4 text-white" />
              </div>
              <span className="font-semibold text-zinc-900">
                Maven Runtime
              </span>
            </div>
          </div>
        </header>

        <main className="flex-1 overflow-y-auto p-6 flex items-center justify-center">
          <div className="max-w-4xl w-full mx-auto space-y-8">
            <div
              className="rounded-xl p-6"
              style={{
                backgroundColor: "#ffffff",
                border: "1px solid #e5e5e5",
              }}
            >
              <div className="flex items-center gap-3 mb-4">
                <div
                  className="w-10 h-10 rounded-xl flex items-center justify-center"
                  style={{ backgroundColor: "#171717" }}
                >
                  <Sparkles className="w-5 h-5 text-white" />
                </div>
                <div>
                  <h3 className="font-semibold" style={{ color: "#171717" }}>
                    Maven Agent
                  </h3>
                  <p className="text-sm" style={{ color: "#6b7280" }}>
                    Your autonomous runtime for code, data, and research
                  </p>
                </div>
              </div>

              <LandingComposer
                onSubmit={handleStartConversation}
                loading={loading}
              />

              <div className="flex flex-wrap gap-2 mt-4">
                {suggestions.slice(0, 4).map((item, i) => (
                  <button
                    key={i}
                    onClick={() => handleStartConversation(item.prompt)}
                    disabled={loading}
                    className="inline-flex items-center gap-2 px-3 py-1.5 rounded-lg text-sm transition-colors hover:bg-zinc-100 disabled:opacity-50"
                    style={{ backgroundColor: "#f4f4f5", color: "#52525b" }}
                  >
                    <item.icon className="w-3.5 h-3.5" />
                    {item.title}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <h2 className="text-sm font-semibold text-zinc-500 uppercase tracking-wider mb-4">
                What Maven can do
              </h2>
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                {suggestions.map((item, i) => (
                  <button
                    key={i}
                    onClick={() => handleStartConversation(item.prompt)}
                    disabled={loading}
                    className="flex items-center gap-3 p-4 rounded-xl text-left transition-all hover:shadow-md hover:border-zinc-300 disabled:opacity-50"
                    style={{
                      backgroundColor: "#ffffff",
                      border: "1px solid #e5e5e5",
                    }}
                  >
                    <div
                      className="w-9 h-9 rounded-lg flex items-center justify-center flex-shrink-0"
                      style={{ backgroundColor: "#f4f4f5" }}
                    >
                      <item.icon className="w-4 h-4 text-zinc-600" />
                    </div>
                    <div>
                      <p
                        className="font-medium text-sm mb-0.5"
                        style={{ color: "#171717" }}
                      >
                        {item.title}
                      </p>
                      <p className="text-sm" style={{ color: "#6b7280" }}>
                        {item.desc}
                      </p>
                    </div>
                  </button>
                ))}
              </div>
            </div>
          </div>
        </main>
      </div>
    </div>
  );
};

export default Overview;
