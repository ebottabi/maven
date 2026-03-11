import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Prism as SyntaxHighlighter } from "react-syntax-highlighter";
import { oneLight } from "react-syntax-highlighter/dist/esm/styles/prism";
import { Copy, Check } from "lucide-react";
import { useState, useCallback } from "react";

const CopyButton = ({ text }: { text: string }) => {
  const [copied, setCopied] = useState(false);

  const handleCopy = useCallback(() => {
    navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  }, [text]);

  return (
    <button
      onClick={handleCopy}
      className="absolute top-2 right-2 p-1.5 rounded-md bg-white/80 hover:bg-white border border-zinc-200 transition-colors"
      title="Copy code"
    >
      {copied ? (
        <Check className="w-3.5 h-3.5 text-emerald-500" />
      ) : (
        <Copy className="w-3.5 h-3.5 text-zinc-400" />
      )}
    </button>
  );
};

const Markdown = ({ content }: { content: string }) => {
  return (
    <div className="markdown-content">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
        code({ className, children, ...props }) {
          const match = /language-(\w+)/.exec(className || "");
          const text = String(children).replace(/\n$/, "");

          if (match) {
            return (
              <div className="relative group my-3 rounded-lg overflow-hidden border border-zinc-200">
                <div className="flex items-center justify-between px-3 py-1.5 bg-zinc-50 border-b border-zinc-200">
                  <span className="text-[11px] font-medium text-zinc-500 uppercase tracking-wide">
                    {match[1]}
                  </span>
                </div>
                <div className="relative">
                  <CopyButton text={text} />
                  <SyntaxHighlighter
                    style={oneLight}
                    language={match[1]}
                    PreTag="div"
                    customStyle={{
                      margin: 0,
                      padding: "1rem",
                      fontSize: "13px",
                      lineHeight: "1.5",
                      background: "#fafafa",
                    }}
                  >
                    {text}
                  </SyntaxHighlighter>
                </div>
              </div>
            );
          }

          return (
            <code
              className="px-1.5 py-0.5 rounded bg-zinc-100 text-zinc-800 text-[13px] font-mono"
              {...props}
            >
              {children}
            </code>
          );
        },
        p({ children }) {
          return <p className="mb-3 last:mb-0 leading-relaxed">{children}</p>;
        },
        h1({ children }) {
          return (
            <h1 className="text-xl font-semibold mt-5 mb-3 first:mt-0" style={{ color: "#171717" }}>
              {children}
            </h1>
          );
        },
        h2({ children }) {
          return (
            <h2 className="text-lg font-semibold mt-4 mb-2 first:mt-0" style={{ color: "#171717" }}>
              {children}
            </h2>
          );
        },
        h3({ children }) {
          return (
            <h3 className="text-base font-semibold mt-3 mb-2 first:mt-0" style={{ color: "#171717" }}>
              {children}
            </h3>
          );
        },
        ul({ children }) {
          return <ul className="list-disc pl-6 mb-3 space-y-1">{children}</ul>;
        },
        ol({ children }) {
          return <ol className="list-decimal pl-6 mb-3 space-y-1">{children}</ol>;
        },
        li({ children }) {
          return <li className="leading-relaxed">{children}</li>;
        },
        blockquote({ children }) {
          return (
            <blockquote className="border-l-3 border-zinc-300 pl-4 my-3 text-zinc-600 italic">
              {children}
            </blockquote>
          );
        },
        table({ children }) {
          return (
            <div className="overflow-x-auto my-3">
              <table className="min-w-full border-collapse text-sm">{children}</table>
            </div>
          );
        },
        thead({ children }) {
          return <thead className="bg-zinc-50">{children}</thead>;
        },
        th({ children }) {
          return (
            <th className="border border-zinc-200 px-3 py-2 text-left font-medium text-zinc-700">
              {children}
            </th>
          );
        },
        td({ children }) {
          return (
            <td className="border border-zinc-200 px-3 py-2 text-zinc-600">{children}</td>
          );
        },
        hr() {
          return <hr className="my-4 border-zinc-200" />;
        },
        a({ href, children }) {
          return (
            <a
              href={href}
              target="_blank"
              rel="noopener noreferrer"
              className="text-blue-600 hover:text-blue-700 underline underline-offset-2"
            >
              {children}
            </a>
          );
        },
        strong({ children }) {
          return <strong className="font-semibold text-zinc-900">{children}</strong>;
        },
        em({ children }) {
          return <em className="italic">{children}</em>;
        },
        }}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
};

export default Markdown;
