import { useState, useEffect } from "react";
import { useNavigate } from "react-router-dom";
import {
  Plus,
  PanelLeftClose,
  MessageSquare,
  LayoutDashboard,
  Settings,
  Trash2,
  X,
  User,
  Lock,
  FileCode,
  FileText,
  FileSpreadsheet,
  Image,
  File,
  Download,
  Brain,
  Search,
  Plus as PlusIcon,
  Pencil,
  Check,
} from "lucide-react";
import type { Conversation, FileRecord, MemoryFact } from "../../api/types";
import { listConversationFiles, listMemory, createMemory, updateMemory, deleteMemory } from "../../api/client";

// Settings Modal
const SettingsModal = ({
  isOpen,
  onClose,
}: {
  isOpen: boolean;
  onClose: () => void;
}) => {
  const [activeTab, setActiveTab] = useState<"profile" | "password" | "memory">("profile");
  const [profileData, setProfileData] = useState({
    name: "Maven User",
    email: "user@maven.dev",
    role: "Developer",
  });
  const [passwordData, setPasswordData] = useState({
    currentPassword: "",
    newPassword: "",
    confirmPassword: "",
  });
  const [facts, setFacts] = useState<MemoryFact[]>([]);
  const [memorySearch, setMemorySearch] = useState("");
  const [newFactContent, setNewFactContent] = useState("");
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editContent, setEditContent] = useState("");

  // Load memory facts when memory tab is active
  useEffect(() => {
    if (isOpen && activeTab === "memory") {
      listMemory(100).then(setFacts).catch(() => setFacts([]));
    }
  }, [isOpen, activeTab]);

  const handleAddFact = async () => {
    if (!newFactContent.trim()) return;
    await createMemory(newFactContent.trim());
    setNewFactContent("");
    const updated = await listMemory(100);
    setFacts(updated);
  };

  const handleUpdateFact = async (id: number) => {
    if (!editContent.trim()) return;
    await updateMemory(id, editContent.trim());
    setEditingId(null);
    const updated = await listMemory(100);
    setFacts(updated);
  };

  const handleDeleteFact = async (id: number) => {
    await deleteMemory(id);
    setFacts((prev) => prev.filter((f) => f.id !== id));
  };

  const filteredFacts = memorySearch
    ? facts.filter((f) =>
        f.content.toLowerCase().includes(memorySearch.toLowerCase())
      )
    : facts;

  if (!isOpen) return null;

  const tabs = [
    { id: "profile" as const, label: "Profile", icon: User },
    { id: "password" as const, label: "Password", icon: Lock },
    { id: "memory" as const, label: "Memory", icon: Brain },
  ];

  return (
    <>
      <div className="fixed inset-0 bg-black/40 z-40" onClick={onClose} />

      <div className="fixed inset-0 z-50 flex items-center justify-center p-4">
        <div
          className="w-full max-w-lg max-h-[90vh] overflow-hidden rounded-2xl flex flex-col animate-slide-in"
          style={{ backgroundColor: "#ffffff" }}
        >
          <div
            className="flex items-center justify-between px-6 py-4 border-b flex-shrink-0"
            style={{ borderColor: "#e5e5e5" }}
          >
            <div className="flex items-center gap-3">
              <div
                className="w-10 h-10 rounded-xl flex items-center justify-center"
                style={{ backgroundColor: "#f4f4f5" }}
              >
                <Settings className="w-5 h-5 text-zinc-600" />
              </div>
              <h2 className="text-lg font-semibold" style={{ color: "#171717" }}>
                Settings
              </h2>
            </div>
            <button
              onClick={onClose}
              className="p-2 rounded-lg hover:bg-zinc-100 transition-colors"
            >
              <X className="w-5 h-5 text-zinc-500" />
            </button>
          </div>

          <div
            className="flex gap-1 px-6 py-3 border-b"
            style={{ borderColor: "#e5e5e5" }}
          >
            {tabs.map((tab) => (
              <button
                key={tab.id}
                onClick={() => setActiveTab(tab.id)}
                className={`flex items-center gap-2 px-4 py-2 rounded-lg text-sm font-medium transition-colors ${
                  activeTab === tab.id
                    ? "bg-zinc-900 text-white"
                    : "text-zinc-600 hover:bg-zinc-100"
                }`}
              >
                <tab.icon className="w-4 h-4" />
                {tab.label}
              </button>
            ))}
          </div>

          <div className="flex-1 overflow-y-auto p-6">
            {activeTab === "profile" && (
              <div className="space-y-5">
                <div>
                  <label className="block text-sm font-medium mb-2" style={{ color: "#171717" }}>
                    Profile Picture
                  </label>
                  <div className="flex items-center gap-4">
                    <div className="w-16 h-16 rounded-full bg-gradient-to-br from-zinc-600 to-zinc-700 flex items-center justify-center">
                      <span className="text-xl font-semibold text-white">M</span>
                    </div>
                    <button
                      className="px-4 py-2 rounded-lg text-sm font-medium transition-colors"
                      style={{ backgroundColor: "#f4f4f5", color: "#52525b" }}
                    >
                      Change
                    </button>
                  </div>
                </div>

                {[
                  { label: "Full Name", value: profileData.name, key: "name" as const, type: "text" },
                  { label: "Email Address", value: profileData.email, key: "email" as const, type: "email" },
                  { label: "Role", value: profileData.role, key: "role" as const, type: "text" },
                ].map((field) => (
                  <div key={field.key}>
                    <label className="block text-sm font-medium mb-2" style={{ color: "#171717" }}>
                      {field.label}
                    </label>
                    <input
                      type={field.type}
                      value={field.value}
                      onChange={(e) => setProfileData({ ...profileData, [field.key]: e.target.value })}
                      className="w-full px-4 py-3 rounded-xl text-sm outline-none transition-all"
                      style={{
                        backgroundColor: "#f9fafb",
                        border: "1px solid #e5e5e5",
                        color: "#171717",
                      }}
                    />
                  </div>
                ))}
              </div>
            )}

            {activeTab === "password" && (
              <div className="space-y-5">
                {[
                  { label: "Current Password", key: "currentPassword" as const, placeholder: "Enter current password" },
                  { label: "New Password", key: "newPassword" as const, placeholder: "Enter new password" },
                  { label: "Confirm New Password", key: "confirmPassword" as const, placeholder: "Confirm new password" },
                ].map((field) => (
                  <div key={field.key}>
                    <label className="block text-sm font-medium mb-2" style={{ color: "#171717" }}>
                      {field.label}
                    </label>
                    <input
                      type="password"
                      value={passwordData[field.key]}
                      onChange={(e) => setPasswordData({ ...passwordData, [field.key]: e.target.value })}
                      placeholder={field.placeholder}
                      className="w-full px-4 py-3 rounded-xl text-sm outline-none transition-all"
                      style={{
                        backgroundColor: "#f9fafb",
                        border: "1px solid #e5e5e5",
                        color: "#171717",
                      }}
                    />
                    {field.key === "newPassword" && (
                      <p className="text-xs text-zinc-500 mt-1.5">
                        Must be at least 8 characters with a number and special character
                      </p>
                    )}
                  </div>
                ))}
              </div>
            )}

            {activeTab === "memory" && (
              <div className="space-y-4">
                {/* Search bar */}
                <div className="relative">
                  <Search className="absolute left-3 top-1/2 -translate-y-1/2 w-4 h-4 text-zinc-400" />
                  <input
                    type="text"
                    value={memorySearch}
                    onChange={(e) => setMemorySearch(e.target.value)}
                    placeholder="Search memories..."
                    className="w-full pl-9 pr-4 py-2.5 rounded-xl text-sm outline-none transition-all"
                    style={{
                      backgroundColor: "#f9fafb",
                      border: "1px solid #e5e5e5",
                      color: "#171717",
                    }}
                  />
                </div>

                {/* Add new memory */}
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={newFactContent}
                    onChange={(e) => setNewFactContent(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && handleAddFact()}
                    placeholder="Add a memory..."
                    className="flex-1 px-4 py-2.5 rounded-xl text-sm outline-none transition-all"
                    style={{
                      backgroundColor: "#f9fafb",
                      border: "1px solid #e5e5e5",
                      color: "#171717",
                    }}
                  />
                  <button
                    onClick={handleAddFact}
                    disabled={!newFactContent.trim()}
                    className="px-3 py-2.5 rounded-xl text-sm font-medium text-white transition-colors disabled:opacity-40"
                    style={{ backgroundColor: "#171717" }}
                  >
                    <PlusIcon className="w-4 h-4" />
                  </button>
                </div>

                {/* Facts list */}
                <div className="space-y-2">
                  {filteredFacts.length === 0 && (
                    <p className="text-sm text-zinc-500 text-center py-8">
                      {memorySearch ? "No matching memories" : "No memories stored yet"}
                    </p>
                  )}

                  {filteredFacts.map((fact) => (
                    <div
                      key={fact.id}
                      className="group rounded-xl p-3 transition-colors"
                      style={{ backgroundColor: "#f9fafb", border: "1px solid #e5e5e5" }}
                    >
                      {editingId === fact.id ? (
                        <div className="flex gap-2">
                          <input
                            type="text"
                            value={editContent}
                            onChange={(e) => setEditContent(e.target.value)}
                            onKeyDown={(e) => e.key === "Enter" && handleUpdateFact(fact.id)}
                            className="flex-1 px-3 py-1.5 rounded-lg text-sm outline-none"
                            style={{ border: "1px solid #d4d4d8", color: "#171717" }}
                            autoFocus
                          />
                          <button
                            onClick={() => handleUpdateFact(fact.id)}
                            className="p-1.5 rounded-lg hover:bg-zinc-200 transition-colors"
                          >
                            <Check className="w-4 h-4 text-green-600" />
                          </button>
                          <button
                            onClick={() => setEditingId(null)}
                            className="p-1.5 rounded-lg hover:bg-zinc-200 transition-colors"
                          >
                            <X className="w-4 h-4 text-zinc-500" />
                          </button>
                        </div>
                      ) : (
                        <>
                          <p className="text-sm" style={{ color: "#171717" }}>
                            {fact.content}
                          </p>
                          <div className="flex items-center justify-between mt-2">
                            <div className="flex items-center gap-2">
                              <span
                                className="text-[10px] px-2 py-0.5 rounded-full font-medium"
                                style={{
                                  backgroundColor: fact.source === "user_stated" ? "#dbeafe" : "#f3f4f6",
                                  color: fact.source === "user_stated" ? "#1d4ed8" : "#6b7280",
                                }}
                              >
                                {fact.source === "user_stated" ? "You" : "Agent"}
                              </span>
                              <span className="text-[10px] text-zinc-400">
                                {fact.category}
                              </span>
                            </div>
                            <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
                              <button
                                onClick={() => {
                                  setEditingId(fact.id);
                                  setEditContent(fact.content);
                                }}
                                className="p-1 rounded hover:bg-zinc-200 transition-colors"
                              >
                                <Pencil className="w-3.5 h-3.5 text-zinc-500" />
                              </button>
                              <button
                                onClick={() => handleDeleteFact(fact.id)}
                                className="p-1 rounded hover:bg-red-50 transition-colors"
                              >
                                <Trash2 className="w-3.5 h-3.5 text-red-500" />
                              </button>
                            </div>
                          </div>
                        </>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>

          <div
            className="flex items-center justify-end gap-3 px-6 py-4 border-t flex-shrink-0"
            style={{ borderColor: "#e5e5e5" }}
          >
            <button
              onClick={onClose}
              className="px-5 py-2.5 rounded-xl text-sm font-medium transition-colors hover:bg-zinc-100"
              style={{ color: "#52525b" }}
            >
              Cancel
            </button>
            <button
              className="px-5 py-2.5 rounded-xl text-sm font-medium text-white transition-colors"
              style={{ backgroundColor: "#171717" }}
            >
              {activeTab === "profile" ? "Save Changes" : "Update Password"}
            </button>
          </div>
        </div>
      </div>
    </>
  );
};

// Relative time formatting
function relativeTime(iso: string): string {
  const now = Date.now();
  const then = new Date(iso).getTime();
  const diff = now - then;
  const mins = Math.floor(diff / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "Yesterday";
  if (days < 7) return `${days}d ago`;
  return new Date(iso).toLocaleDateString();
}

// File type icon mapping
function FileIcon({ type, className }: { type: string; className?: string }) {
  switch (type) {
    case "code":
      return <FileCode className={className} />;
    case "document":
      return <FileText className={className} />;
    case "data":
      return <FileSpreadsheet className={className} />;
    case "image":
      return <Image className={className} />;
    default:
      return <File className={className} />;
  }
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

// Main Sidebar Component
interface SidebarProps {
  isOpen: boolean;
  onClose: () => void;
  conversations: Conversation[];
  currentId?: string;
  activePage?: "dashboard";
  onNewChat: () => void;
  onSelectChat: (id: string) => void;
  onDeleteChat?: (id: string) => void;
  onFileClick?: (file: FileRecord) => void;
}

const Sidebar = ({
  isOpen,
  onClose,
  conversations,
  currentId,
  activePage,
  onNewChat,
  onSelectChat,
  onDeleteChat,
  onFileClick,
}: SidebarProps) => {
  const navigate = useNavigate();
  const [showSettingsModal, setShowSettingsModal] = useState(false);
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [files, setFiles] = useState<FileRecord[]>([]);

  // Fetch files when viewing a conversation
  useEffect(() => {
    if (!currentId) {
      setFiles([]);
      return;
    }
    listConversationFiles(currentId).then(setFiles).catch(() => setFiles([]));
  }, [currentId]);

  if (!isOpen) return null;

  return (
    <>
      <aside
        className="w-[260px] flex-shrink-0 flex flex-col"
        style={{ backgroundColor: "#171717" }}
      >
        <div className="h-14 flex items-center justify-between px-3">
          <button
            onClick={onClose}
            className="p-2 rounded-lg hover:bg-white/10 transition-colors"
          >
            <PanelLeftClose className="w-5 h-5 text-zinc-400" />
          </button>
          <button
            onClick={onNewChat}
            className="p-2 rounded-lg hover:bg-white/10 transition-colors"
          >
            <Plus className="w-5 h-5 text-zinc-400" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto px-2 py-2">
          <div className="mb-4">
            <button
              onClick={() => navigate("/overview")}
              className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-lg text-left transition-colors mb-1 ${
                activePage === "dashboard" ? "bg-white/10" : "hover:bg-white/5"
              }`}
            >
              <LayoutDashboard
                className={`w-4 h-4 ${
                  activePage === "dashboard" ? "text-zinc-400" : "text-zinc-500"
                }`}
              />
              <span
                className={`text-sm ${
                  activePage === "dashboard" ? "text-white" : "text-zinc-300"
                }`}
              >
                Dashboard
              </span>
            </button>
          </div>

          <div className="border-t border-white/10 pt-4">
            <p className="px-3 py-2 text-[11px] font-medium text-zinc-500 uppercase tracking-wider">
              Recent Chats
            </p>
          </div>

          {conversations.length === 0 && (
            <p className="px-3 py-4 text-xs text-zinc-600 text-center">
              No conversations yet
            </p>
          )}

          {conversations.map((conv) => (
            <div
              key={conv.id}
              className="relative"
              onMouseEnter={() => setHoveredId(conv.id)}
              onMouseLeave={() => setHoveredId(null)}
            >
              <button
                onClick={() => onSelectChat(conv.id)}
                className={`w-full flex items-start gap-3 px-3 py-2.5 rounded-lg text-left transition-colors mb-1 ${
                  conv.id === currentId ? "bg-white/10" : "hover:bg-white/5"
                }`}
              >
                <MessageSquare className="w-4 h-4 text-zinc-500 mt-0.5 flex-shrink-0" />
                <div className="flex-1 min-w-0">
                  <p className="text-sm text-white font-medium truncate">
                    {conv.title}
                  </p>
                  <p className="text-xs text-zinc-500 truncate">
                    {relativeTime(conv.updated_at)}
                  </p>
                </div>
              </button>
              {hoveredId === conv.id && onDeleteChat && (
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    onDeleteChat(conv.id);
                  }}
                  className="absolute right-2 top-2.5 p-1 rounded hover:bg-white/10 transition-colors"
                >
                  <Trash2 className="w-3.5 h-3.5 text-zinc-500" />
                </button>
              )}
            </div>
          ))}

          {/* Files section — visible when a conversation is selected and has files */}
          {currentId && files.length > 0 && (
            <>
              <div className="border-t border-white/10 pt-4 mt-2">
                <p className="px-3 py-2 text-[11px] font-medium text-zinc-500 uppercase tracking-wider">
                  Files ({files.length})
                </p>
              </div>

              {files.map((file) => (
                <button
                  key={file.id}
                  onClick={() => onFileClick?.(file)}
                  className="w-full flex items-center gap-3 px-3 py-2 rounded-lg text-left hover:bg-white/5 transition-colors mb-0.5 group"
                >
                  <FileIcon
                    type={file.file_type}
                    className="w-4 h-4 text-zinc-500 flex-shrink-0"
                  />
                  <div className="flex-1 min-w-0">
                    <p className="text-sm text-zinc-300 truncate">
                      {file.filename}
                    </p>
                    <p className="text-[11px] text-zinc-600">
                      {formatBytes(file.size_bytes)} · {relativeTime(file.created_at)}
                    </p>
                  </div>
                  <a
                    href={`/files/${file.path}`}
                    download={file.filename}
                    onClick={(e) => e.stopPropagation()}
                    className="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-white/10 transition-all"
                  >
                    <Download className="w-3.5 h-3.5 text-zinc-500" />
                  </a>
                </button>
              ))}
            </>
          )}
        </div>

        <div className="p-3 border-t border-white/10">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-3 px-2 py-1">
              <div className="w-8 h-8 rounded-full bg-gradient-to-br from-zinc-600 to-zinc-700 flex items-center justify-center">
                <span className="text-xs font-semibold text-white">M</span>
              </div>
              <span className="text-sm text-zinc-300">Maven User</span>
            </div>
            <button
              onClick={() => setShowSettingsModal(true)}
              className="p-2 rounded-lg hover:bg-white/10 transition-colors"
              title="Settings"
            >
              <Settings className="w-4 h-4 text-zinc-500" />
            </button>
          </div>
        </div>
      </aside>

      <SettingsModal
        isOpen={showSettingsModal}
        onClose={() => setShowSettingsModal(false)}
      />
    </>
  );
};

export default Sidebar;
