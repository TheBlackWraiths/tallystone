import { openUrl } from "@tauri-apps/plugin-opener";
import type { ReactNode } from "react";

/** Minimal, safe Markdown renderer (no HTML injection). Supports headings, lists, task lists,
 *  quotes, code blocks, bold, italic, inline code, links and @mentions. */

const INLINE = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)\s]+\)|\*[^*\s][^*]*\*|_[^_\s][^_]*_|@[\p{L}][\p{L}\d]*(?: [\p{Lu}][\p{L}\d]*)?|https?:\/\/[^\s)]+)/gu;

function inline(text: string, key: string): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  let i = 0;
  for (const m of text.matchAll(INLINE)) {
    const t = m[0];
    const at = m.index ?? 0;
    if (at > last) out.push(text.slice(last, at));
    const k = `${key}-${i++}`;
    if (t.startsWith("**")) out.push(<strong key={k}>{inline(t.slice(2, -2), k)}</strong>);
    else if (t.startsWith("`")) out.push(<code key={k} className="rounded bg-hover px-1 py-0.5 font-mono text-[12px]">{t.slice(1, -1)}</code>);
    else if (t.startsWith("[")) {
      const [, label, url] = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(t) ?? [];
      out.push(<Link key={k} url={url} label={label} />);
    } else if (t.startsWith("http")) out.push(<Link key={k} url={t} label={t} />);
    else if (t.startsWith("@")) out.push(<span key={k} className="rounded bg-accent/15 px-0.5 font-medium text-accent">{t}</span>);
    else out.push(<em key={k}>{inline(t.slice(1, -1), k)}</em>);
    last = at + t.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

function Link({ url, label }: { url?: string; label?: string }) {
  const safe = url && /^(https?:|mailto:)/i.test(url);
  if (!safe) return <span>{label}</span>;
  return (
    <a
      href={url}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        openUrl(url).catch(() => {});
      }}
      className="text-accent underline underline-offset-2 hover:opacity-80"
    >
      {label}
    </a>
  );
}

export function Markdown({ text, onToggleTask }: { text: string; onToggleTask?: (line: number) => void }) {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const blocks: ReactNode[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const k = `b${i}`;
    if (line.startsWith("```")) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i].startsWith("```")) body.push(lines[i++]);
      i++;
      blocks.push(
        <pre key={k} className="overflow-x-auto rounded-lg border border-line bg-app p-3 font-mono text-[12px] leading-relaxed">
          {body.join("\n")}
        </pre>,
      );
      continue;
    }
    const h = /^(#{1,3})\s+(.*)$/.exec(line);
    if (h) {
      const cls = h[1].length === 1 ? "text-base font-semibold" : h[1].length === 2 ? "text-[15px] font-semibold" : "text-sm font-semibold";
      blocks.push(<div key={k} className={cls}>{inline(h[2], k)}</div>);
      i++;
      continue;
    }
    if (/^\s*([-*]|\d+\.)\s+/.test(line)) {
      const ordered = /^\s*\d+\./.test(line);
      const items: ReactNode[] = [];
      while (i < lines.length && /^\s*([-*]|\d+\.)\s+/.test(lines[i])) {
        const raw = lines[i].replace(/^\s*([-*]|\d+\.)\s+/, "");
        const task = /^\[( |x|X)\]\s+(.*)$/.exec(raw);
        const lineNo = i;
        items.push(
          task ? (
            <li key={i} className="flex list-none items-start gap-2 -ml-5">
              <input
                type="checkbox"
                checked={task[1] !== " "}
                disabled={!onToggleTask}
                onChange={() => onToggleTask?.(lineNo)}
                onClick={(e) => e.stopPropagation()}
                className="mt-[3px] accent-[var(--c-accent)]"
              />
              <span className={task[1] !== " " ? "text-muted line-through" : ""}>{inline(task[2], `${k}-${i}`)}</span>
            </li>
          ) : (
            <li key={i}>{inline(raw, `${k}-${i}`)}</li>
          ),
        );
        i++;
      }
      blocks.push(
        ordered ? <ol key={k} className="list-decimal space-y-0.5 pl-5">{items}</ol> : <ul key={k} className="list-disc space-y-0.5 pl-5">{items}</ul>,
      );
      continue;
    }
    if (line.startsWith(">")) {
      const body: string[] = [];
      while (i < lines.length && lines[i].startsWith(">")) body.push(lines[i++].replace(/^>\s?/, ""));
      blocks.push(<blockquote key={k} className="border-l-2 border-line-strong pl-3 text-muted">{inline(body.join(" "), k)}</blockquote>);
      continue;
    }
    if (/^(-{3,}|\*{3,})$/.test(line.trim())) {
      blocks.push(<hr key={k} className="border-line" />);
      i++;
      continue;
    }
    if (!line.trim()) {
      i++;
      continue;
    }
    const para: string[] = [];
    while (i < lines.length && lines[i].trim() && !/^(#{1,3}\s|```|>|\s*([-*]|\d+\.)\s+)/.test(lines[i])) para.push(lines[i++]);
    blocks.push(
      <p key={k} className="whitespace-pre-wrap">
        {inline(para.join("\n"), k)}
      </p>,
    );
  }
  return <div className="space-y-2 text-[13px] leading-relaxed">{blocks}</div>;
}

/** Toggle the task checkbox on a given source line. */
export function toggleTaskLine(text: string, line: number) {
  const lines = text.split("\n");
  const l = lines[line];
  if (l === undefined) return text;
  lines[line] = /\[ \]/.test(l) ? l.replace("[ ]", "[x]") : l.replace(/\[(x|X)\]/, "[ ]");
  return lines.join("\n");
}
