import { ArrowLeft, ArrowRight, Braces, Check, ChevronDown, Copy, Hash, Loader2, MessageSquare, Pencil, Plug, Plus, RefreshCw, Send, Trash2, Webhook as WebhookIcon, X, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type ApiStatus, type DeliveryResult, type DigestConfig, type Webhook, type WebhookDelivery, type WebhookFormat } from "../../lib/api";
import { useStore } from "../../lib/store";
import { cn, timeAgo } from "../../lib/utils";
import { Button, IconButton, Input, Modal, Toggle } from "../ui";
import { Card, Dot, Page } from "./kit";
import { t as tr } from "../../lib/i18n";

const EVENTS: [string, string, string][] = [
  ["card.created", "Card created", "A new card is added"],
  ["card.updated", "Card edited", "Title, description, dates or labels change"],
  ["card.moved", "Card moved", "A card moves to another list"],
  ["card.completed", "Card completed", "A card is marked done"],
  ["card.archived", "Card archived", "A card is archived"],
  ["card.deleted", "Card deleted", "A card is permanently deleted"],
  ["comment.added", "New comment", "Someone comments on a card"],
];

const FORMATS: { id: WebhookFormat; label: string; icon: typeof Hash; blurb: string; how: string; placeholder: string }[] = [
  {
    id: "discord",
    label: "Discord",
    icon: MessageSquare,
    blurb: "Post updates to a Discord channel",
    how: "In Discord: Channel settings → Integrations → Webhooks → New webhook → Copy webhook URL.",
    placeholder: "https://discord.com/api/webhooks/…",
  },
  {
    id: "slack",
    label: "Slack",
    icon: Hash,
    blurb: "Post updates to a Slack channel",
    how: "In Slack: create an app at api.slack.com/apps → Incoming Webhooks → Add new webhook → Copy URL.",
    placeholder: "https://hooks.slack.com/services/…",
  },
  {
    id: "json",
    label: "Your own app",
    icon: Braces,
    blurb: "Send full JSON to any URL (Zapier, n8n, scripts)",
    how: "Tallystone sends a POST request with a JSON body describing the event and the card.",
    placeholder: "https://example.com/hooks/tallystone",
  },
];
const fmt = (id: WebhookFormat) => FORMATS.find((f) => f.id === id) ?? FORMATS[2];

function eventSummary(events: string) {
  if (events.trim() === "*" || !events.trim()) return "All events";
  const ids = events.split(",").map((e) => e.trim());
  const names = ids.map((id) => EVENTS.find((e) => e[0] === id)?.[1] ?? id);
  return names.length > 3 ? `${names.slice(0, 3).join(", ")} +${names.length - 3}` : names.join(", ");
}

function host(url: string) {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Animated explainer: board → Tallystone → destination. */
function HowItWorks() {
  const steps = [
    { icon: Zap, label: "Something happens", sub: "A card is created, moved or done" },
    { icon: WebhookIcon, label: "Tallystone sends it", sub: "Instantly, as a web request" },
    { icon: MessageSquare, label: "It shows up there", sub: "Discord, Slack or your own app" },
  ];
  return (
    <div className="relative grid grid-cols-3 gap-3 py-4">
      <div className="pointer-events-none absolute left-[16%] right-[16%] top-[34px] h-px overflow-hidden bg-line-strong">
        <span className="absolute top-0 h-px w-1/4 bg-accent" style={{ animation: "travel 2.4s linear infinite" }} />
      </div>
      {steps.map((st, i) => (
        <div key={i} className="relative flex flex-col items-center text-center">
          <div className="anim-pop flex h-9 w-9 items-center justify-center rounded-full border border-line-strong bg-card" style={{ animationDelay: `${i * 120}ms` }}>
            <st.icon size={16} />
          </div>
          <div className="mt-2 text-[12.5px] font-medium">{st.label}</div>
          <div className="text-[11px] text-muted">{st.sub}</div>
        </div>
      ))}
    </div>
  );
}

function TestButton({ id, onDone }: { id: number; onDone: () => void }) {
  const s = useStore();
  const [state, setState] = useState<"idle" | "busy" | DeliveryResult>("idle");
  const run = async () => {
    setState("busy");
    const r = await s.run(() => api.testWebhook(id));
    setState(r ?? "idle");
    onDone();
    setTimeout(() => setState("idle"), 3500);
  };
  if (state === "busy") return <Button size="sm" disabled><Loader2 size={13} className="animate-spin" /> Sending</Button>;
  if (state !== "idle")
    return (
      <span className={cn("flex h-7 items-center gap-1.5 rounded-md px-2 text-xs", state.ok ? "anim-pop text-emerald-500" : "anim-shake text-rose-400")}>
        {state.ok ? <Check size={14} /> : <X size={14} />}
        {state.ok ? `Delivered · ${state.durationMs} ms` : state.status}
      </span>
    );
  return <Button size="sm" icon={Send} className="press" onClick={run}>{tr("Send test")}</Button>;
}

function History({ hook }: { hook: Webhook }) {
  const [rows, setRows] = useState<WebhookDelivery[] | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => {
    api.listWebhookDeliveries(hook.id).then(setRows).catch(() => setRows([]));
  }, [hook.id, hook.lastStatus]);
  if (!rows) return <div className="shimmer mx-4 mb-4 h-16 rounded-lg" />;
  if (!rows.length) return <div className="px-4 pb-4 text-xs text-subtle">Nothing sent yet. Use "Send test" or change a card.</div>;
  return (
    <div className="stagger space-y-1 px-3 pb-3">
      {rows.map((d) => (
        <div key={d.id} className="rounded-lg border border-line">
          <button className="flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs" onClick={() => setOpen(open === d.id ? null : d.id)}>
            <Dot tone={d.ok ? "ok" : "bad"} />
            <span className="w-28 font-medium">{EVENTS.find((e) => e[0] === d.event)?.[1] ?? (d.event === "ping" ? "Test" : d.event)}</span>
            <span className={cn("flex-1", d.ok ? "text-muted" : "text-rose-400")}>{d.status}</span>
            <span className="text-subtle">{d.durationMs} ms · {timeAgo(d.createdAt)}</span>
            <ChevronDown size={13} className={cn("text-subtle transition-transform", open === d.id && "rotate-180")} />
          </button>
          {open === d.id && (
            <pre className="anim-drop max-h-56 overflow-auto border-t border-line bg-app px-3 py-2 font-mono text-[11px] leading-5 text-muted">
              {(() => {
                try {
                  return JSON.stringify(JSON.parse(d.payload), null, 2);
                } catch {
                  return d.payload;
                }
              })()}
            </pre>
          )}
        </div>
      ))}
    </div>
  );
}

function WebhookItem({ hook, onEdit, reload }: { hook: Webhook; onEdit: () => void; reload: () => void }) {
  const s = useStore();
  const [open, setOpen] = useState(false);
  const F = fmt(hook.format);
  const [lastStatus, lastAt] = hook.lastStatus.split(" · ");
  const lastOk = /^2\d\d/.test(lastStatus ?? "");
  return (
    <div className={cn("lift overflow-hidden rounded-xl border bg-card", hook.enabled ? "border-line-strong" : "border-line opacity-70")}>
      <div className="flex items-center gap-3 px-4 py-3">
        <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-line-strong bg-app">
          <F.icon size={16} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 text-[13px] font-medium">
            <span className="truncate">{hook.name || F.label}</span>
            {hook.lastStatus && <Dot tone={lastOk ? "ok" : "bad"} />}
          </div>
          <div className="truncate text-xs text-muted">
            {host(hook.url)} · {eventSummary(hook.events)}
            {lastAt && ` · last sent ${timeAgo(Number(lastAt))}`}
          </div>
        </div>
        <TestButton id={hook.id} onDone={reload} />
        <IconButton icon={Pencil} label="Edit webhook" size={14} className="h-7 w-7" onClick={onEdit} />
        <IconButton
          icon={Trash2}
          label="Delete webhook"
          size={14}
          className="h-7 w-7"
          onClick={() =>
            s.ask({
              title: "Delete webhook?",
              message: `Tallystone will stop sending updates to ${host(hook.url)}.`,
              action: "Delete",
              onConfirm: async () => {
                await s.run(() => api.deleteWebhook(hook.id));
                reload();
              },
            })
          }
        />
        <Toggle
          checked={hook.enabled}
          onChange={async (v) => {
            await s.run(() => api.saveWebhook({ id: hook.id, name: hook.name, url: hook.url, events: hook.events, format: hook.format, enabled: v }));
            reload();
          }}
        />
      </div>
      <button className="flex w-full items-center gap-1.5 border-t border-line px-4 py-1.5 text-[11.5px] text-muted hover:bg-hover/40 hover:text-fg" onClick={() => setOpen(!open)}>
        <ChevronDown size={12} className={cn("transition-transform", open && "rotate-180")} />
        Delivery history
      </button>
      {open && <div className="anim-drop pt-1"><History hook={hook} /></div>}
    </div>
  );
}

function Editor({ hook, onClose, onSaved }: { hook: Webhook | null; onClose: () => void; onSaved: () => void }) {
  const s = useStore();
  const [step, setStep] = useState(hook ? 1 : 0);
  const [format, setFormat] = useState<WebhookFormat>(hook?.format ?? "discord");
  const [name, setName] = useState(hook?.name ?? "");
  const [url, setUrl] = useState(hook?.url ?? "");
  const [events, setEvents] = useState<string[]>(hook ? (hook.events.trim() === "*" ? EVENTS.map((e) => e[0]) : hook.events.split(",").map((e) => e.trim())) : ["card.created", "card.moved", "card.completed", "comment.added"]);
  const [preview, setPreview] = useState("");
  const F = fmt(format);
  const urlOk = /^https?:\/\/\S+\.\S+/.test(url.trim());
  useEffect(() => {
    if (step === 2) api.previewWebhook(format, events[0] ?? "card.created").then(setPreview).catch(() => setPreview(""));
  }, [step, format, events.join(",")]);
  const save = async () => {
    const all = events.length === EVENTS.length;
    const id = await s.run(() => api.saveWebhook({ id: hook?.id ?? null, name: name.trim() || F.label, url, events: all ? "*" : events.join(","), format, enabled: hook?.enabled ?? true }));
    if (id) {
      s.notify(hook ? "Webhook updated" : "Webhook added. Send a test to check it works.");
      onSaved();
      onClose();
    }
  };
  const steps = ["Destination", "Address", "Events"];
  return (
    <Modal open onClose={onClose} title={hook ? "Edit webhook" : "Add webhook"} width="max-w-xl">
      <div className="flex items-center gap-2 border-b border-line px-5 py-3">
        {steps.map((label, i) => (
          <div key={label} className="flex items-center gap-2">
            {i > 0 && <span className={cn("h-px w-6 transition-colors", i <= step ? "bg-fg/60" : "bg-line-strong")} />}
            <button onClick={() => (i < step || (i === 2 && urlOk) || i === 1) && setStep(i)} className={cn("flex items-center gap-1.5 text-xs transition-colors", i === step ? "font-semibold text-fg" : i < step ? "text-fg" : "text-subtle")}>
              <span className={cn("flex h-5 w-5 items-center justify-center rounded-full border text-[10px] transition-all", i < step ? "border-fg bg-fg text-app" : i === step ? "border-fg" : "border-line-strong")}>
                {i < step ? <Check size={11} className="anim-pop" /> : i + 1}
              </span>
              {label}
            </button>
          </div>
        ))}
      </div>
      <div key={step} className="anim-slide min-h-[260px] px-5 py-4">
        {step === 0 && (
          <div className="space-y-2">
            <p className="mb-3 text-[13px] text-muted">Where should Tallystone send updates?</p>
            {FORMATS.map((f) => (
              <button
                key={f.id}
                onClick={() => {
                  setFormat(f.id);
                  setStep(1);
                }}
                className={cn("lift press flex w-full items-center gap-3 rounded-xl border p-3 text-left", format === f.id ? "border-fg/50 bg-card" : "border-line hover:border-line-strong")}
              >
                <div className="flex h-10 w-10 items-center justify-center rounded-lg border border-line-strong bg-app"><f.icon size={18} /></div>
                <div className="flex-1">
                  <div className="text-[13.5px] font-medium">{f.label}</div>
                  <div className="text-xs text-muted">{f.blurb}</div>
                </div>
                <ArrowRight size={15} className="text-subtle" />
              </button>
            ))}
          </div>
        )}
        {step === 1 && (
          <div className="space-y-4">
            <div className="flex gap-2 rounded-lg border border-line bg-app px-3 py-2.5 text-xs leading-5 text-muted">
              <F.icon size={14} className="mt-0.5 shrink-0" />
              {F.how}
            </div>
            <label className="block">
              <span className="mb-1 block text-xs font-medium text-muted">Webhook URL</span>
              <Input autoFocus value={url} placeholder={F.placeholder} onChange={(e) => setUrl(e.target.value)} className={cn(url && !urlOk && "border-rose-500/60")} />
            </label>
            <label className="block">
              <span className="mb-1 block text-xs font-medium text-muted">Name <span className="font-normal text-subtle">(optional)</span></span>
              <Input value={name} placeholder={`e.g. ${F.label} #updates`} onChange={(e) => setName(e.target.value)} />
            </label>
          </div>
        )}
        {step === 2 && (
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <p className="text-[13px] text-muted">Send a message when…</p>
              <button className="text-xs text-muted hover:text-fg" onClick={() => setEvents(events.length === EVENTS.length ? [] : EVENTS.map((e) => e[0]))}>
                {events.length === EVENTS.length ? "Clear all" : "Select all"}
              </button>
            </div>
            <div className="grid grid-cols-2 gap-1.5">
              {EVENTS.map(([id, label, desc]) => {
                const on = events.includes(id);
                return (
                  <button
                    key={id}
                    onClick={() => setEvents(on ? events.filter((e) => e !== id) : [...events, id])}
                    className={cn("press flex items-start gap-2 rounded-lg border p-2.5 text-left transition-colors", on ? "border-fg/40 bg-card" : "border-line hover:border-line-strong")}
                  >
                    <span className={cn("mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors", on ? "border-fg bg-fg text-app" : "border-line-strong")}>
                      {on && <Check size={11} className="anim-pop" />}
                    </span>
                    <span>
                      <span className="block text-[12.5px] font-medium">{label}</span>
                      <span className="block text-[11px] text-muted">{desc}</span>
                    </span>
                  </button>
                );
              })}
            </div>
            {preview && (
              <div>
                <div className="mb-1 text-[11px] font-medium uppercase tracking-wide text-subtle">What gets sent</div>
                <pre className="anim-fade max-h-36 overflow-auto rounded-lg border border-line bg-app px-3 py-2 font-mono text-[11px] leading-5 text-muted">{preview}</pre>
              </div>
            )}
          </div>
        )}
      </div>
      <div className="flex items-center justify-between border-t border-line px-5 py-3">
        <Button variant="ghost" icon={ArrowLeft} onClick={() => (step ? setStep(step - 1) : onClose())}>{step ? "Back" : "Cancel"}</Button>
        {step < 2 ? (
          step > 0 && <Button variant="primary" onClick={() => setStep(step + 1)} disabled={step === 1 && !urlOk}>Next <ArrowRight size={14} /></Button>
        ) : (
          <Button variant="primary" className="press" onClick={save} disabled={!events.length || !urlOk}>{hook ? "Save changes" : "Add webhook"}</Button>
        )}
      </div>
    </Modal>
  );
}

function LocalApi() {
  const s = useStore();
  const [st, setSt] = useState<ApiStatus | null>(null);
  const [port, setPort] = useState("");
  useEffect(() => {
    api.apiStatus().then((x) => { setSt(x); setPort(String(x.port)); }).catch(() => {});
  }, []);
  if (!st) return null;
  return (
    <Card
      title="Local REST API"
      description="Let scripts and tools on this computer read boards and add cards. Only reachable from this computer."
      actions={<Toggle checked={st.running} onChange={async (v) => { const x = await s.run(() => api.setApiEnabled(v, Number(port) || undefined)); if (x) setSt(x); }} />}
    >
      <div className="space-y-2 py-3 text-xs">
        <div className="flex items-center gap-2">
          <span className="w-12 text-muted">Port</span>
          <Input value={port} className="h-7 w-24" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} disabled={st.running} />
          <span className="flex items-center gap-1.5 text-subtle"><Dot tone={st.running ? "ok" : "idle"} />{st.running ? `Listening on http://127.0.0.1:${st.port}` : "Off"}</span>
        </div>
        <div className="flex items-center gap-2">
          <span className="w-12 text-muted">Token</span>
          <code className="min-w-0 flex-1 truncate rounded bg-app px-2 py-1 font-mono">{st.token}</code>
          <IconButton icon={Copy} label="Copy token" size={13} className="h-7 w-7" onClick={() => navigator.clipboard.writeText(st.token).then(() => s.notify("Token copied"))} />
          <IconButton icon={RefreshCw} label="Regenerate token" size={13} className="h-7 w-7" onClick={async () => { const x = await s.run(() => api.regenerateApiToken()); if (x) setSt(x); }} />
        </div>
        <pre className="overflow-x-auto rounded-lg border border-line bg-app p-2.5 font-mono text-[11px] leading-5 text-muted">
{`GET  /api/workspaces
GET  /api/boards
GET  /api/boards/{id}
GET  /api/search?q=text
POST /api/cards   {"listId":1,"title":"…","dueDate":"2026-12-24","priority":2}
Header: Authorization: Bearer <token>`}
        </pre>
      </div>
    </Card>
  );
}

function DigestCard() {
  const s = useStore();
  const [cfg, setCfg] = useState<DigestConfig | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.getDigest().then(setCfg).catch(() => {});
  }, []);
  if (!cfg) return null;
  const save = async (next: DigestConfig) => {
    setCfg(next);
    if (next.enabled && !/^https?:\/\//.test(next.url)) return;
    await s.run(() => api.saveDigest(next));
  };
  const test = async () => {
    setBusy(true);
    try {
      const text = await api.sendDigestNow(cfg.url, cfg.frequency, cfg.workspaceId);
      setPreview(text);
      s.notify("Digest sent");
    } catch (e) {
      s.notify(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title="Digest" description="A summary of what's overdue, due soon and recently finished, posted to a Discord or Slack channel on a schedule. Sent from this computer while Tallystone is running.">
      <div className="space-y-3 pb-4">
        <label className="flex items-center gap-3">
          <Toggle checked={cfg.enabled} onChange={(v) => save({ ...cfg, enabled: v })} />
          <span className="text-[13px]">Send a digest</span>
        </label>
        <Input value={cfg.url} onChange={(e) => setCfg({ ...cfg, url: e.target.value })} onBlur={() => save(cfg)} placeholder="https://discord.com/api/webhooks/… or https://hooks.slack.com/…" />
        <div className="flex flex-wrap items-center gap-2 text-[13px]">
          <select value={cfg.frequency} onChange={(e) => save({ ...cfg, frequency: e.target.value as "daily" | "weekly" })} className="h-8 rounded-md border border-line-strong bg-card px-2">
            <option value="daily">Every day</option>
            <option value="weekly">Every Monday</option>
          </select>
          <span className="text-muted">at</span>
          <select value={cfg.hour} onChange={(e) => save({ ...cfg, hour: Number(e.target.value) })} className="h-8 rounded-md border border-line-strong bg-card px-2">
            {Array.from({ length: 24 }, (_, h) => <option key={h} value={h}>{new Date(2000, 0, 1, h).toLocaleTimeString([], { hour: "numeric" })}</option>)}
          </select>
          <span className="text-muted">for</span>
          <select value={cfg.workspaceId} onChange={(e) => save({ ...cfg, workspaceId: Number(e.target.value) })} className="h-8 rounded-md border border-line-strong bg-card px-2">
            <option value={0}>All workspaces</option>
            {s.workspaces.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
          </select>
          <span className="flex-1" />
          <Button size="sm" variant="ghost" onClick={async () => setPreview(await api.previewDigest(cfg.frequency, cfg.workspaceId))}>Preview</Button>
          <Button size="sm" icon={busy ? Loader2 : Send} disabled={busy || !/^https?:\/\//.test(cfg.url)} onClick={test}>{tr("Send now")}</Button>
        </div>
        {preview && <pre className="anim-drop max-h-64 overflow-auto whitespace-pre-wrap rounded-lg border border-line bg-card p-3 text-xs text-muted">{preview}</pre>}
      </div>
    </Card>
  );
}

export function WebhooksPage() {
  const [hooks, setHooks] = useState<Webhook[] | null>(null);
  const [editing, setEditing] = useState<Webhook | "new" | null>(null);
  const load = () => api.listWebhooks().then(setHooks).catch(() => setHooks([]));
  useEffect(() => {
    load();
  }, []);
  return (
    <Page
      icon={Plug}
      title={tr("Integrations")}
      description="Send board updates to Discord, Slack or your own tools, and script Tallystone locally."
      actions={<Button variant="primary" icon={Plus} className="press" onClick={() => setEditing("new")}>Add webhook</Button>}
    >
      <DigestCard />
      <Card title={tr("Webhooks")} description="A webhook is a web address another app gives you. Tallystone posts a message to it whenever something you choose happens.">
        <HowItWorks />
        <div className="space-y-2 pb-4">
          {hooks === null && <div className="shimmer h-16 rounded-xl" />}
          {hooks?.length === 0 && (
            <button onClick={() => setEditing("new")} className="lift flex w-full flex-col items-center gap-1 rounded-xl border border-dashed border-line-strong py-6 text-center hover:bg-hover/30">
              <Plus size={18} className="text-muted" />
              <span className="text-[13px] font-medium">Add your first webhook</span>
              <span className="text-xs text-muted">Takes about a minute with Discord or Slack</span>
            </button>
          )}
          <div className="stagger space-y-2">
            {hooks?.map((h) => <WebhookItem key={h.id} hook={h} onEdit={() => setEditing(h)} reload={load} />)}
          </div>
        </div>
      </Card>
      <LocalApi />
      {editing && <Editor hook={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={load} />}
    </Page>
  );
}
