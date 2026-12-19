import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Archive, Columns3, LayoutTemplate, Plus, RotateCcw, Star, Trash2, FolderPlus, Check, Upload } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Template } from "../lib/api";
import { useStore } from "../lib/store";
import { bindings, SHORTCUT_DEFS } from "../lib/shortcuts";
import { cn, errMsg, swatch, timeAgo } from "../lib/utils";
import { Button, EmptyState, IconButton, Input, Kbd, Modal, useContextMenu } from "./ui";
import { t as tr } from "../lib/i18n";

// ---------- Home (workspace boards) ----------

export function HomeView() {
  const s = useStore();
  const ctx = useContextMenu((c) => c.open);
  const ws = s.workspaces.find((w) => w.id === s.workspaceId);
  if (!ws)
    return (
      <EmptyState
        icon={FolderPlus}
        title="No workspace"
        description="Create a workspace from the switcher in the sidebar to start organizing boards."
      />
    );
  const boards = s.boards.filter((b) => b.workspaceId === ws.id && !b.archived);
  const archived = s.boards.filter((b) => b.workspaceId === ws.id && b.archived);
  const importBoard = async () => {
    const path = await openDialog({ multiple: false, directory: false, filters: [{ name: "Board or spreadsheet", extensions: ["json", "csv"] }] });
    if (!path || Array.isArray(path)) return;
    const id = await s.run(() => api.importBoard(ws.id, path));
    if (id) {
      await s.refreshNav();
      await s.openBoard(id);
      s.notify("Board imported");
    }
  };
  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-5xl px-8 py-8">
        <div className="mb-6 flex items-end justify-between">
          <div>
            <h1 className="text-xl font-semibold">{ws.name}</h1>
            <p className="mt-1 text-[13px] text-muted">
              {boards.length} board{boards.length === 1 ? "" : "s"}
            </p>
          </div>
          <div className="flex gap-2">
            <Button icon={Upload} onClick={importBoard} title="Import a Tallystone or Trello board, an Asana JSON export, or a CSV from Asana, Jira, Notion or a spreadsheet">
              Import
            </Button>
            <Button variant="primary" icon={Plus} onClick={() => s.set({ newBoardOpen: true })}>
              New board
            </Button>
          </div>
        </div>
        {boards.length === 0 ? (
          <div className="rounded-xl border border-dashed border-line-strong">
            <EmptyState
              icon={Columns3}
              title="No boards in this workspace"
              description="Boards hold your lists and cards. Start from scratch or pick a template."
              action={
                <Button variant="primary" icon={Plus} onClick={() => s.set({ newBoardOpen: true })}>
                  Create board
                </Button>
              }
            />
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(230px,1fr))] gap-3">
            {boards.map((b) => (
              <button
                key={b.id}
                onClick={() => s.openBoard(b.id)}
                onContextMenu={(e) =>
                  ctx(e, [
                    { label: "Open", icon: Columns3, onClick: () => s.openBoard(b.id) },
                    {
                      label: b.starred ? "Unstar" : "Star",
                      icon: Star,
                      onClick: async () => {
                        await s.run(() => api.toggleStarBoard(b.id));
                        s.refreshNav();
                      },
                    },
                    {
                      label: "Archive",
                      icon: Archive,
                      onClick: async () => {
                        await s.run(() => api.archiveBoard(b.id, true));
                        s.refreshNav();
                      },
                    },
                    { separator: true },
                    {
                      label: "Delete board",
                      icon: Trash2,
                      danger: true,
                      onClick: () =>
                        s.ask({
                          title: "Delete board",
                          message: `"${b.name}" and all of its lists and cards will be permanently deleted.`,
                          action: "Delete board",
                          always: true,
                          onConfirm: async () => {
                            await s.run(() => api.deleteBoard(b.id));
                            s.refreshNav();
                          },
                        }),
                    },
                  ])
                }
                className="group relative flex h-28 flex-col overflow-hidden rounded-xl border border-line bg-panel p-4 text-left transition-colors hover:border-line-strong hover:bg-card/60"
              >
                {b.background && <span className={cn("absolute inset-x-0 top-0 h-1", swatch(b.background))} />}
                <div className="flex w-full items-start gap-2">
                  <span className="flex-1 truncate text-[14px] font-medium">{b.name}</span>
                  {b.starred && <Star size={14} className="fill-current text-muted" />}
                </div>
                {b.description && <p className="mt-1 line-clamp-2 text-xs text-muted">{b.description}</p>}
                <span className="mt-auto text-[11px] text-subtle">Updated {timeAgo(b.updatedAt)}</span>
              </button>
            ))}
            <button
              onClick={() => s.set({ newBoardOpen: true })}
              className="flex h-28 items-center justify-center gap-2 rounded-xl border border-dashed border-line-strong text-[13px] text-muted transition-colors hover:border-subtle hover:text-fg"
            >
              <Plus size={15} /> New board
            </button>
          </div>
        )}
        {archived.length > 0 && (
          <div className="mt-10">
            <h2 className="mb-2 text-[11px] font-medium uppercase tracking-wide text-subtle">Archived boards</h2>
            <div className="divide-y divide-line rounded-xl border border-line bg-panel">
              {archived.map((b) => (
                <div key={b.id} className="flex items-center gap-3 px-4 py-2.5">
                  <Archive size={15} className="text-subtle" />
                  <span className="flex-1 truncate text-[13px]">{b.name}</span>
                  <Button
                    size="sm"
                    icon={RotateCcw}
                    onClick={async () => {
                      await s.run(() => api.archiveBoard(b.id, false));
                      s.refreshNav();
                    }}
                  >
                    Restore
                  </Button>
                  <IconButton
                    icon={Trash2}
                    label={tr("Delete permanently")}
                    size={14}
                    className="h-7 w-7"
                    onClick={() =>
                      s.ask({
                        title: "Delete board",
                        message: `"${b.name}" and all of its lists and cards will be permanently deleted.`,
                        action: "Delete board",
                        always: true,
                        onConfirm: async () => {
                          await s.run(() => api.deleteBoard(b.id));
                          s.refreshNav();
                        },
                      })
                    }
                  />
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

// ---------- New board dialog ----------

export function NewBoardDialog() {
  const s = useStore();
  const [name, setName] = useState("");
  const [templates, setTemplates] = useState<Template[]>([]);
  const [tpl, setTpl] = useState<number | null>(null);
  const [wsId, setWsId] = useState<number | null>(s.workspaceId);
  const presetTemplate = s.presetTemplate;

  useEffect(() => {
    api
      .listTemplates()
      .then((t) => {
        setTemplates(t);
        if (presetTemplate) {
          setTpl(presetTemplate);
          const found = t.find((x) => x.id === presetTemplate);
          if (found) setName(found.name);
        }
      })
      .catch((e) => s.notify(errMsg(e)));
  }, []);

  const close = () => s.set({ newBoardOpen: false, presetTemplate: null });
  const create = async () => {
    if (!wsId || !name.trim()) return;
    const id = await s.run(() => api.createBoard(wsId, name.trim(), tpl));
    if (id) {
      close();
      await s.refreshNav();
      await s.openBoard(id);
    }
  };

  return (
    <Modal
      open
      onClose={close}
      title="Create board"
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button variant="primary" onClick={create} disabled={!name.trim() || !wsId}>
            Create board
          </Button>
        </>
      }
    >
      <div className="space-y-4 p-5">
        <div className="flex gap-3">
          <label className="block flex-1 space-y-1.5">
            <span className="text-xs text-muted">Board name</span>
            <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && create()} placeholder="e.g. Website redesign" />
          </label>
          <label className="block w-44 space-y-1.5">
            <span className="text-xs text-muted">Workspace</span>
            <select
              value={wsId ?? ""}
              onChange={(e) => setWsId(Number(e.target.value))}
              className="h-8 w-full rounded-md border border-line-strong bg-app px-2 text-[13px] text-fg outline-none"
            >
              {s.workspaces.map((w) => (
                <option key={w.id} value={w.id}>
                  {w.name}
                </option>
              ))}
            </select>
          </label>
        </div>
        <div>
          <span className="text-xs text-muted">Start from</span>
          <div className="mt-1.5 grid max-h-72 grid-cols-2 gap-2 overflow-y-auto">
            <TemplateOption selected={tpl === null} onClick={() => setTpl(null)} title="Blank board" subtitle="To do · In progress · Done" />
            {templates.map((t) => (
              <TemplateOption
                key={t.id}
                selected={tpl === t.id}
                onClick={() => setTpl(t.id)}
                title={t.name}
                subtitle={t.listNames.join(" · ")}
                badge={t.cardCount > 0 ? `${t.cardCount} cards` : undefined}
              />
            ))}
          </div>
        </div>
      </div>
    </Modal>
  );
}

function TemplateOption({
  selected,
  onClick,
  title,
  subtitle,
  badge,
}: {
  selected: boolean;
  onClick: () => void;
  title: string;
  subtitle: string;
  badge?: string;
}) {
  return (
    <button
      onClick={onClick}
      className={cn(
        "relative rounded-lg border p-3 text-left transition-colors",
        selected ? "border-subtle bg-hover" : "border-line-strong hover:bg-hover/50",
      )}
    >
      <div className="flex items-center gap-2 pr-5">
        <span className="truncate text-[13px] font-medium">{title}</span>
        {badge && <span className="rounded bg-line-strong/60 px-1.5 text-[10px] text-muted">{badge}</span>}
      </div>
      <p className="mt-1 truncate text-xs text-subtle">{subtitle}</p>
      {selected && <Check size={14} className="absolute right-3 top-3 text-fg" />}
    </button>
  );
}

// ---------- Templates ----------

export function TemplatesView() {
  const s = useStore();
  const [templates, setTemplates] = useState<Template[] | null>(null);
  const load = () => api.listTemplates().then(setTemplates).catch((e) => s.notify(errMsg(e)));
  useEffect(() => {
    load();
  }, []);

  const use = (t: Template) => s.set({ newBoardOpen: true, presetTemplate: t.id });

  const builtin = templates?.filter((t) => t.builtin) ?? [];
  const custom = templates?.filter((t) => !t.builtin) ?? [];

  const Grid = ({ items }: { items: Template[] }) => (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3">
      {items.map((t) => (
        <div key={t.id} className="flex flex-col rounded-xl border border-line bg-panel p-4">
          <div className="flex items-start gap-2">
            <LayoutTemplate size={16} className="mt-0.5 text-muted" />
            <div className="min-w-0 flex-1">
              <div className="truncate text-[14px] font-medium">{t.name}</div>
              {t.description && <p className="mt-0.5 text-xs text-muted">{t.description}</p>}
            </div>
            {!t.builtin && (
              <IconButton
                icon={Trash2}
                label="Delete template"
                className="h-7 w-7"
                size={14}
                onClick={() =>
                  s.ask({
                    title: "Delete template",
                    message: `The template "${t.name}" will be deleted. Boards created from it are not affected.`,
                    action: "Delete",
                    onConfirm: async () => {
                      await s.run(() => api.deleteTemplate(t.id));
                      load();
                    },
                  })
                }
              />
            )}
          </div>
          <div className="mt-3 flex gap-1 overflow-hidden">
            {t.listNames.slice(0, 5).map((l, i) => (
              <div key={i} className="min-w-0 flex-1 rounded-md border border-line bg-app px-1.5 py-1">
                <div className="truncate text-[10px] text-muted">{l}</div>
                <div className="mt-1 h-1.5 rounded-sm bg-line" />
                <div className="mt-1 h-1.5 w-2/3 rounded-sm bg-line" />
              </div>
            ))}
          </div>
          <div className="mt-4 flex items-center justify-between">
            <span className="text-[11px] text-subtle">
              {t.listNames.length} lists{t.cardCount ? ` · ${t.cardCount} cards` : ""}
            </span>
            <Button size="sm" onClick={() => use(t)} disabled={!s.workspaces.length}>
              Use template
            </Button>
          </div>
        </div>
      ))}
    </div>
  );

  return (
    <div className="flex-1 overflow-y-auto">
      <div className="mx-auto max-w-5xl space-y-8 px-8 py-8">
        <div>
          <h1 className="text-xl font-semibold">Templates</h1>
          <p className="mt-1 text-[13px] text-muted">Start new boards from a reusable structure. Save any board as a template from its board menu.</p>
        </div>
        <section>
          <h2 className="mb-3 text-[11px] font-medium uppercase tracking-wide text-subtle">Built-in</h2>
          <Grid items={builtin} />
        </section>
        <section>
          <h2 className="mb-3 text-[11px] font-medium uppercase tracking-wide text-subtle">Your templates</h2>
          {templates && custom.length === 0 ? (
            <div className="rounded-xl border border-dashed border-line-strong">
              <EmptyState
                icon={LayoutTemplate}
                title="No custom templates"
                description="Open a board, then choose “Save as template” from the board menu."
              />
            </div>
          ) : (
            <Grid items={custom} />
          )}
        </section>
      </div>
    </div>
  );
}

// ---------- Settings ----------

export function ShortcutList() {
  const overrides = useStore((x) => x.settings.shortcuts);
  const b = bindings(overrides);
  return (
    <div className="divide-y divide-line">
      {SHORTCUT_DEFS.map((d) => (
        <div key={d.id} className="flex items-center justify-between py-2 text-[13px]">
          <span className="text-muted">
            {d.label}
            {d.board && <span className="ml-1.5 text-[11px] text-subtle">(board)</span>}
          </span>
          <span className="flex gap-1">
            {b[d.id].split(/(?<=\S) (?=\S)/).map((step, i) => (
              <span key={i} className="flex gap-1">
                {i > 0 && <span className="text-subtle">then</span>}
                {step.split("+").map((k) => <Kbd key={k}>{k}</Kbd>)}
              </span>
            ))}
          </span>
        </div>
      ))}
    </div>
  );
}

export function ShortcutsModal() {
  const set = useStore((s) => s.set);
  return (
    <Modal open onClose={() => set({ shortcutsOpen: false })} title="Keyboard shortcuts">
      <div className="px-5 py-2">
        <ShortcutList />
      </div>
    </Modal>
  );
}

export function ConfirmDialog() {
  const confirm = useStore((s) => s.confirm);
  const { set, run } = useStore.getState();
  const [busy, setBusy] = useState(false);
  if (!confirm) return null;
  const close = () => set({ confirm: null });
  return (
    <Modal
      open
      onClose={close}
      title={tr(confirm.title)}
      width="max-w-sm"
      footer={
        <>
          {/* Cancel has focus, so pressing Enter by accident doesn't delete anything. */}
          <Button variant="ghost" autoFocus onClick={close}>
            {tr("Cancel")}
          </Button>
          <Button
            variant="danger"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              await run(async () => confirm.onConfirm());
              setBusy(false);
              close();
            }}
          >
            {tr(confirm.action)}
          </Button>
        </>
      }
    >
      <p className="px-5 py-4 text-[13px] leading-5 text-muted">{tr(confirm.message)}</p>
    </Modal>
  );
}
