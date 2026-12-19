import { createPortal } from "react-dom";
import { create } from "zustand";
import { useStore } from "../../lib/store";
import { Loader2, X, type LucideIcon } from "lucide-react";
import React, {
  forwardRef,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
} from "react";
import { cn } from "../../lib/utils";
import { t as tr } from "../../lib/i18n";

// ---------- Buttons ----------

type Variant = "primary" | "secondary" | "ghost" | "danger";
const VARIANTS: Record<Variant, string> = {
  primary: "bg-card border border-line-strong text-fg font-semibold hover:bg-hover hover:border-subtle/60",
  secondary: "border border-line-strong text-fg hover:bg-hover",
  ghost: "text-muted hover:text-fg hover:bg-hover",
  danger: "bg-rose-500/15 text-rose-300 light:text-rose-700 hover:bg-rose-500/25",
};

export const Button = forwardRef<
  HTMLButtonElement,
  ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; icon?: LucideIcon; size?: "sm" | "md"; loading?: boolean }
>(({ variant = "secondary", icon: Icon, size = "md", className, children, loading, disabled, ...rest }, ref) => (
  <button
    ref={ref}
    disabled={disabled || loading}
    aria-busy={loading || undefined}
    className={cn(
      "inline-flex items-center justify-center gap-1.5 rounded-lg font-medium transition-colors disabled:opacity-40 disabled:pointer-events-none outline-none focus-visible:ring-2 focus-visible:ring-line-strong",
      size === "sm" ? "h-7 px-2.5 text-xs" : "h-8 px-3 text-[13px]",
      VARIANTS[variant],
      className,
    )}
    {...rest}
  >
    {loading ? <Loader2 size={size === "sm" ? 14 : 15} strokeWidth={2} className="animate-spin" /> : Icon && <Icon size={size === "sm" ? 14 : 15} strokeWidth={2} />}
    {children}
  </button>
));

export const IconButton = forwardRef<
  HTMLButtonElement,
  ButtonHTMLAttributes<HTMLButtonElement> & { icon: LucideIcon; label: string; active?: boolean; size?: number; spinning?: boolean }
>(({ icon: Icon, label, active, size = 16, className, spinning, ...rest }, ref) => (
  <button
    ref={ref}
    title={label}
    aria-label={label}
    className={cn(
      "inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md transition-colors outline-none focus-visible:ring-2 focus-visible:ring-line-strong",
      active ? "bg-hover text-fg" : "text-muted hover:bg-hover hover:text-fg",
      className,
    )}
    {...rest}
  >
    <Icon size={size} strokeWidth={1.75} className={spinning ? "animate-spin" : undefined} />
  </button>
));

// ---------- Inputs ----------

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(({ className, ...rest }, ref) => (
  <input
    ref={ref}
    className={cn(
      "h-8 rounded-lg border border-line-strong bg-app px-2.5 text-[13px] text-fg placeholder:text-subtle outline-none focus:border-subtle",
      !/(^|\s)(w-|flex-1)/.test(className ?? "") && "w-full",
      className,
    )}
    {...rest}
  />
));

export const Kbd = ({ children }: { children: ReactNode }) => (
  <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded border border-line-strong bg-panel px-1 font-sans text-[11px] text-muted">
    {children}
  </kbd>
);

export function InlineEdit({
  value,
  onSave,
  className,
  inputClassName,
  autoEdit,
  onCancel,
  placeholder,
}: {
  value: string;
  onSave: (v: string) => void;
  className?: string;
  inputClassName?: string;
  autoEdit?: boolean;
  onCancel?: () => void;
  placeholder?: string;
}) {
  const [editing, setEditing] = useState(!!autoEdit);
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  if (!editing)
    return (
      <div className={cn("cursor-text truncate", className)} onClick={() => setEditing(true)} title="Click to edit">
        {value || <span className="text-subtle">{placeholder}</span>}
      </div>
    );
  const commit = () => {
    setEditing(false);
    const v = draft.trim();
    if (v && v !== value) onSave(v);
    else {
      setDraft(value);
      onCancel?.();
    }
  };
  return (
    <input
      autoFocus
      value={draft}
      placeholder={placeholder}
      onFocus={(e) => e.target.select()}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") commit();
        if (e.key === "Escape") {
          e.preventDefault();
          setDraft(value);
          setEditing(false);
          onCancel?.();
        }
      }}
      className={cn("w-full rounded border border-line-strong bg-app px-1.5 text-fg outline-none", inputClassName)}
    />
  );
}

// ---------- Escape layers ----------

interface Layer { kind: "dialog" | "float"; skipInputs: boolean; onEscape: () => void }
const layers: Layer[] = [];

const editable = (t: EventTarget | null) => {
  const el = t as HTMLElement | null;
  return !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable);
};

/**
 * Escape closes only the top-most open layer: a picker or popover inside a
 * dialog closes on its own, leaving the dialog (and what you typed) alone.
 * Floating layers take Escape first; dialogs only when nothing inside handled it.
 */
export function useEscapeLayer(active: boolean, onEscape: () => void, kind: "dialog" | "float" = "dialog", skipInputs = false) {
  const cb = useRef(onEscape);
  cb.current = onEscape;
  useEffect(() => {
    if (!active) return;
    const layer: Layer = { kind, skipInputs, onEscape: () => cb.current() };
    layers.push(layer);
    return () => {
      const i = layers.indexOf(layer);
      if (i >= 0) layers.splice(i, 1);
    };
  }, [active]);
}

/** True while any dialog, popover or picker is open. */
export const anyLayerOpen = () => layers.length > 0 || !!document.querySelector("[role=dialog], [aria-modal=true]");

window.addEventListener(
  "keydown",
  (e) => {
    const top = layers[layers.length - 1];
    if (e.key !== "Escape" || !top) return;
    if (top.kind === "float") {
      e.stopPropagation();
      e.preventDefault();
      top.onEscape();
      return;
    }
    if (top.skipInputs && editable(e.target)) return;
    // Let fields inside the dialog handle Escape first (cancel an edit): they mark it handled with preventDefault.
    window.setTimeout(() => {
      if (!e.defaultPrevented && layers[layers.length - 1] === top) top.onEscape();
    }, 0);
  },
  true,
);

// ---------- Modal ----------

const FOCUSABLE = "a[href], button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex='-1'])";

/** Keep keyboard focus inside a dialog while it's open, and give it back afterwards. */
export function useFocusTrap(ref: React.RefObject<HTMLElement | null>, active: boolean, focusContainer = false) {
  useEffect(() => {
    if (!active) return;
    const before = document.activeElement as HTMLElement | null;
    const el = ref.current;
    // Focus the first field (or the dialog) unless something inside already has focus.
    const t = window.setTimeout(() => {
      if (!el || el.contains(document.activeElement)) return;
      if (focusContainer) return el.focus({ preventScroll: true });
      const first = el.querySelector<HTMLElement>("input:not([disabled]), textarea:not([disabled]), select:not([disabled])") ?? el.querySelector<HTMLElement>(FOCUSABLE);
      (first ?? el).focus({ preventScroll: true });
    }, 0);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || !el) return;
      const items = [...el.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((x) => x.offsetParent !== null);
      if (!items.length) return;
      const first = items[0]!, last = items[items.length - 1]!;
      if (e.shiftKey && (document.activeElement === first || !el.contains(document.activeElement))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", key);
    return () => {
      window.clearTimeout(t);
      document.removeEventListener("keydown", key);
      if (before && document.contains(before)) before.focus({ preventScroll: true });
    };
  }, [active]);
}

export function Modal({
  open,
  onClose,
  title,
  children,
  width = "max-w-md",
  footer,
}: {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  children: ReactNode;
  width?: string;
  footer?: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  useEscapeLayer(open, onClose);
  useFocusTrap(box, open);
  if (!open) return null;
  // Drawn at the top of the window: an animated or scrolling container around
  // the component that opens it would otherwise clip the dialog.
  return createPortal(
    <div
      className="anim-fade fixed inset-0 z-40 flex items-start justify-center overflow-y-auto bg-overlay px-4 py-[8vh]"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={typeof title === "string" ? title : undefined}
        className={cn("anim-scale w-full rounded-xl border border-line-strong bg-panel shadow-2xl shadow-black/40", width)}
      >
        {title && (
          <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
            <h2 className="text-sm font-semibold">{title}</h2>
            <IconButton icon={X} label={tr("Close")} onClick={onClose} className="-mr-2 h-7 w-7" />
          </div>
        )}
        {children}
        {footer && <div className="flex justify-end gap-2 border-t border-line px-5 py-3">{footer}</div>}
      </div>
    </div>,
    document.body,
  );
}

// ---------- Popover ----------

export function Popover({
  trigger,
  children,
  align = "left",
  width = "w-56",
  open: controlledOpen,
  onOpenChange,
  className,
}: {
  className?: string;
  trigger: (p: { open: boolean; toggle: () => void }) => ReactNode;
  children: ReactNode | ((close: () => void) => ReactNode);
  align?: "left" | "right";
  width?: string;
  open?: boolean;
  onOpenChange?: (o: boolean) => void;
}) {
  const [innerOpen, setInnerOpen] = useState(false);
  const open = controlledOpen ?? innerOpen;
  const setOpen = (o: boolean) => (onOpenChange ? onOpenChange(o) : setInnerOpen(o));
  const ref = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  // The panel is drawn at the top of the window (a portal), so cards, scroll
  // areas and animations around the trigger can't clip or cover it.
  const [pos, setPos] = useState<{ left: number; top: number; up: boolean } | null>(null);
  useLayoutEffect(() => {
    if (!open) return setPos(null);
    const place = () => {
      const a = ref.current?.getBoundingClientRect();
      const el = panel.current;
      if (!a || !el) return;
      const w = el.offsetWidth;
      const h = el.offsetHeight;
      const up = a.bottom + 6 + h > window.innerHeight - 8 && a.top - 6 - h > 8;
      const left = Math.max(8, Math.min(align === "right" ? a.right - w : a.left, window.innerWidth - w - 8));
      setPos({ left, top: up ? a.top - 6 - h : a.bottom + 6, up });
    };
    place();
    // Content can change size after opening (search results, async lists).
    const ro = new ResizeObserver(place);
    if (panel.current) ro.observe(panel.current);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [open, align]);
  useEffect(() => {
    if (!open) return;
    const inside = (t: EventTarget | null) => !!t && (ref.current?.contains(t as Node) || panel.current?.contains(t as Node));
    const down = (e: MouseEvent) => !inside(e.target) && setOpen(false);
    // Scrolling the page underneath would leave the panel floating in place.
    const scroll = (e: Event) => !inside(e.target) && setOpen(false);
    document.addEventListener("mousedown", down);
    window.addEventListener("scroll", scroll, true);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("scroll", scroll, true);
    };
  });
  useEscapeLayer(open, () => setOpen(false), "float");
  const close = () => setOpen(false);
  return (
    <div className={cn("relative", className)} ref={ref}>
      {trigger({ open, toggle: () => setOpen(!open) })}
      {open &&
        createPortal(
          <div
            ref={panel}
            style={{ left: pos?.left ?? -9999, top: pos?.top ?? -9999 }}
            className={cn(
              "fixed z-[55] max-h-[calc(100vh-16px)] overflow-y-auto rounded-lg border border-line-strong bg-panel p-1 text-fg shadow-lg shadow-black/20",
              pos && (pos.up ? "anim-fade" : "anim-drop"),
              width,
            )}
          >
            {typeof children === "function" ? children(close) : children}
          </div>,
          document.body,
        )}
    </div>
  );
}

export function MenuItem({
  icon: Icon,
  children,
  onClick,
  danger,
  hint,
  active,
}: {
  icon?: LucideIcon;
  children: ReactNode;
  onClick?: () => void;
  danger?: boolean;
  hint?: ReactNode;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-8 w-full items-center gap-2 rounded-md px-2 text-left text-[13px] transition-colors outline-none focus-visible:bg-hover",
        danger ? "text-rose-300 light:text-rose-700 hover:bg-rose-500/10" : "text-fg hover:bg-hover",
        active && "bg-hover",
      )}
    >
      {Icon && <Icon size={15} strokeWidth={1.75} className={danger ? "" : "text-muted"} />}
      <span className="flex-1 truncate">{children}</span>
      {hint && <span className="text-[11px] text-subtle">{hint}</span>}
    </button>
  );
}

export const MenuSeparator = () => <div className="my-1 h-px bg-line" />;
export const MenuLabel = ({ children }: { children: ReactNode }) => (
  <div className="px-2 pb-1 pt-1.5 text-[11px] font-medium uppercase tracking-wide text-subtle">{children}</div>
);

// ---------- Context menu ----------

export type CtxItem =
  | { label: string; icon?: LucideIcon; onClick: () => void; danger?: boolean; hint?: string }
  | { separator: true }
  | { heading: string };

interface CtxState {
  menu: { x: number; y: number; items: CtxItem[] } | null;
  open: (e: { clientX: number; clientY: number; preventDefault: () => void }, items: CtxItem[]) => void;
  close: () => void;
}
export const useContextMenu = create<CtxState>((set) => ({
  menu: null,
  open: (e, items) => {
    e.preventDefault();
    set({ menu: { x: e.clientX, y: e.clientY, items } });
  },
  close: () => set({ menu: null }),
}));

export function ContextMenuHost() {
  const { menu, close } = useContextMenu();
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: 0, y: 0 });
  useLayoutEffect(() => {
    if (!menu || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    setPos({
      x: Math.min(menu.x, window.innerWidth - r.width - 8),
      y: Math.min(menu.y, window.innerHeight - r.height - 8),
    });
  }, [menu]);
  useEffect(() => {
    if (!menu) return;
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && close();
    document.addEventListener("mousedown", down);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, [menu, close]);
  useEscapeLayer(!!menu, close, "float");
  if (!menu) return null;
  return (
    <div
      ref={ref}
      style={{ left: pos.x, top: pos.y }}
      className="anim-drop fixed z-50 min-w-48 rounded-lg border border-line-strong bg-panel p-1 shadow-lg shadow-black/25"
      onContextMenu={(e) => e.preventDefault()}
    >
      {menu.items.map((it, i) =>
        "separator" in it ? (
          <MenuSeparator key={i} />
        ) : "heading" in it ? (
          <MenuLabel key={i}>{it.heading}</MenuLabel>
        ) : (
          <MenuItem
            key={i}
            icon={it.icon}
            danger={it.danger}
            hint={it.hint}
            onClick={() => {
              close();
              it.onClick();
            }}
          >
            {it.label}
          </MenuItem>
        ),
      )}
    </div>
  );
}

// ---------- Empty state ----------

export function EmptyState({
  icon: Icon,
  title,
  description,
  action,
}: {
  icon: LucideIcon;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center px-6 py-16 text-center">
      <div className="mb-4 flex h-12 w-12 items-center justify-center rounded-xl border border-line-strong bg-panel">
        <Icon size={20} strokeWidth={1.5} className="text-muted" />
      </div>
      <h3 className="text-sm font-semibold">{title}</h3>
      {description && <p className="mt-1 max-w-xs text-[13px] text-muted">{description}</p>}
      {action && <div className="mt-5">{action}</div>}
    </div>
  );
}

// ---------- Form controls ----------

export const Select = forwardRef<HTMLSelectElement, React.SelectHTMLAttributes<HTMLSelectElement>>(({ className, ...rest }, ref) => (
  <select
    ref={ref}
    className={cn(
      "h-8 rounded-lg border border-line-strong bg-app px-2 text-[13px] text-fg outline-none focus:border-subtle disabled:opacity-50",
      className,
    )}
    {...rest}
  />
));

export const Textarea = forwardRef<HTMLTextAreaElement, React.TextareaHTMLAttributes<HTMLTextAreaElement>>(({ className, ...rest }, ref) => (
  <textarea
    ref={ref}
    className={cn(
      "w-full resize-y rounded-lg border border-line-strong bg-app px-2.5 py-2 text-[13px] text-fg placeholder:text-subtle outline-none focus:border-subtle",
      className,
    )}
    {...rest}
  />
));

export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label?: string; disabled?: boolean }) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors disabled:opacity-40",
        checked ? "border-accent bg-accent" : "border-line-strong bg-hover",
      )}
    >
      <span
        className={cn(
          "absolute h-3.5 w-3.5 rounded-full transition-transform",
          checked ? "translate-x-[18px] bg-app" : "translate-x-[2px] bg-muted",
        )}
      />
    </button>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <div className="mb-1 text-xs font-medium text-muted">{label}</div>
      {children}
      {hint && <div className="mt-1 text-[11px] text-subtle">{hint}</div>}
    </label>
  );
}

export function Tabs<T extends string>({ value, onChange, items, className }: { value: T; onChange: (v: T) => void; items: { id: T; label: string; icon?: LucideIcon }[]; className?: string }) {
  return (
    <div role="tablist" className={cn("flex items-center gap-0.5 rounded-lg border border-line bg-app p-0.5", className)}>
      {items.map((it) => (
        <button
          key={it.id}
          type="button"
          role="tab"
          aria-selected={value === it.id}
          tabIndex={value === it.id ? 0 : -1}
          onClick={() => onChange(it.id)}
          onKeyDown={(e) => {
            // Arrow keys move between tabs, like other tab strips.
            if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
            e.preventDefault();
            const i = items.findIndex((x) => x.id === value);
            const next = items[(i + (e.key === "ArrowRight" ? 1 : -1) + items.length) % items.length];
            onChange(next.id);
            const btns = e.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>("[role=tab]");
            btns?.[items.indexOf(next)]?.focus();
          }}
          className={cn(
            "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-[12.5px] transition-colors outline-none focus-visible:ring-2 focus-visible:ring-line-strong",
            value === it.id ? "bg-card text-fg shadow-sm shadow-black/10 ring-1 ring-line-strong" : "text-muted hover:text-fg",
          )}
        >
          {it.icon && <it.icon size={14} strokeWidth={1.75} />}
          {it.label}
        </button>
      ))}
    </div>
  );
}

export function Progress({ value, max, className, tone }: { value: number; max: number; className?: string; tone?: string }) {
  const pct = max > 0 ? Math.min(100, (value / max) * 100) : 0;
  return (
    <div className={cn("h-1.5 overflow-hidden rounded-full bg-hover", className)}>
      <div className={cn("h-full rounded-full transition-[width]", tone ?? "bg-accent")} style={{ width: `${pct}%` }} />
    </div>
  );
}

export function Section({ title, description, children, actions }: { title: string; description?: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <section className="rounded-xl border border-line bg-panel">
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="text-sm font-semibold">{title}</h2>
          {description && <p className="mt-0.5 text-xs text-muted">{description}</p>}
        </div>
        {actions}
      </div>
      <div className="px-5 py-4">{children}</div>
    </section>
  );
}

// ---------- Avatars ----------

const AVATAR_BG: Record<string, string> = {
  slate: "bg-neutral-500", red: "bg-red-500", amber: "bg-amber-500", emerald: "bg-emerald-500",
  sky: "bg-sky-500", violet: "bg-violet-500", rose: "bg-rose-500", teal: "bg-teal-500",
};

export function Avatar({ name, color, size = 22, className, title, src }: { name: string; color: string; size?: number; className?: string; title?: string; src?: string }) {
  const text = name.split(/\s+/).filter(Boolean).slice(0, 2).map((p) => p[0]!.toUpperCase()).join("") || "?";
  if (src) {
    return (
      <img
        src={src}
        alt={name}
        title={title ?? name}
        draggable={false}
        style={{ width: size, height: size }}
        className={cn("inline-block shrink-0 rounded-full bg-card object-cover ring-2 ring-panel", className)}
      />
    );
  }
  return (
    <span
      title={title ?? name}
      style={{ width: size, height: size, fontSize: Math.max(9, size * 0.42) }}
      className={cn("inline-flex shrink-0 items-center justify-center rounded-full font-semibold text-white ring-2 ring-panel", AVATAR_BG[color] ?? AVATAR_BG.slate, className)}
    >
      {text}
    </span>
  );
}

/** Avatar of a local member, with their profile picture when they have one. */
export function MemberAvatar({ memberId, name, color, size, title }: { memberId: number | null | undefined; name: string; color?: string; size?: number; title?: string }) {
  const m = useStore((s) => (memberId ? s.members.find((x) => x.id === memberId) : undefined));
  return <Avatar name={m?.name ?? name} color={m?.color ?? color ?? "sky"} src={m?.avatar || undefined} size={size} title={title} />;
}

export function AvatarStack({ members, size = 20, max = 3 }: { members: { id: number; name: string; color: string; avatar?: string }[]; size?: number; max?: number }) {
  const shown = members.slice(0, max);
  return (
    <span className="inline-flex -space-x-1.5">
      {shown.map((m) => (
        <Avatar key={m.id} name={m.name} color={m.color} size={size} src={m.avatar} />
      ))}
      {members.length > max && (
        <span style={{ width: size, height: size }} className="inline-flex items-center justify-center rounded-full bg-hover text-[10px] text-muted ring-2 ring-panel">
          +{members.length - max}
        </span>
      )}
    </span>
  );
}
