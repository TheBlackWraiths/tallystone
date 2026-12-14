import { Check, ClipboardCopy, ClipboardPaste, Monitor, Moon, Palette, RotateCcw, Sun, Wand2 } from "lucide-react";
import { useEffect, useState } from "react";
import { THEME_PRESETS, THEME_TOKENS, useStore, type CustomTheme, type Settings, type ThemeToken } from "../../lib/store";
import { ACCENTS, cn } from "../../lib/utils";
import { Button } from "../ui";
import { BoolSetting, Card, Page, Row, Segmented } from "./kit";
import { language, LANGUAGES, setLanguage, t as tr } from "../../lib/i18n";

const DARK = THEME_PRESETS.Graphite.colors;
const LIGHT: CustomTheme["colors"] = { app: "#fafafa", panel: "#ffffff", card: "#ffffff", hover: "#f0f0f0", line: "#e5e5e5", "line-strong": "#d4d4d4", fg: "#171717", muted: "#525252", subtle: "#a3a3a3", accent: "#171717" };

/** A tiny rendering of the app in a set of colors. */
function Preview({ c, className }: { c: CustomTheme["colors"]; className?: string }) {
  return (
    <div className={cn("flex h-20 overflow-hidden rounded-lg border", className)} style={{ background: c.app, borderColor: c["line-strong"] }}>
      <div className="w-1/4 space-y-1.5 p-2" style={{ background: c.panel, borderRight: `1px solid ${c.line}` }}>
        <div className="h-1.5 w-3/4 rounded-full" style={{ background: c.fg, opacity: 0.85 }} />
        <div className="h-1.5 w-1/2 rounded-full" style={{ background: c.muted }} />
        <div className="h-1.5 w-2/3 rounded-full" style={{ background: c.subtle }} />
      </div>
      <div className="flex flex-1 gap-1.5 p-2">
        {[0, 1].map((i) => (
          <div key={i} className="flex-1 space-y-1.5 rounded-md p-1.5" style={{ background: c.panel, border: `1px solid ${c.line}` }}>
            <div className="space-y-1 rounded p-1.5" style={{ background: c.card, border: `1px solid ${c["line-strong"]}` }}>
              <div className="h-1.5 w-4/5 rounded-full" style={{ background: c.fg, opacity: 0.85 }} />
              <div className="h-1 w-1/2 rounded-full" style={{ background: i ? c.accent : c.muted }} />
            </div>
            <div className="h-3 rounded" style={{ background: c.hover }} />
          </div>
        ))}
      </div>
    </div>
  );
}

function ThemeTile({ id, label, icon: Icon, colors }: { id: Settings["theme"]; label: string; icon: typeof Sun; colors: CustomTheme["colors"] }) {
  const { settings, setSetting } = useStore();
  const on = settings.theme === id;
  return (
    <button onClick={() => setSetting("theme", id)} className={cn("lift press group rounded-xl border p-2 text-left", on ? "border-fg/60 bg-card" : "border-line hover:border-line-strong")}>
      <Preview c={colors} />
      <div className="mt-2 flex items-center gap-1.5 px-0.5 text-[12.5px] font-medium">
        <Icon size={13} className="text-muted" />
        {label}
        {on && <Check size={13} className="anim-pop ml-auto" />}
      </div>
    </button>
  );
}

function hexOk(v: string) {
  return /^#[0-9a-f]{6}$/i.test(v);
}

function ColorRow({ token, label, desc }: { token: ThemeToken; label: string; desc: string }) {
  const { settings, setSetting } = useStore();
  const ct = settings.customTheme;
  const value = ct.colors[token];
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const set = (v: string) => {
    setText(v);
    if (hexOk(v)) setSetting("customTheme", { ...ct, colors: { ...ct.colors, [token]: v.toLowerCase() } });
  };
  return (
    <div className="flex items-center gap-3 border-b border-line py-2.5 last:border-0">
      <label className="press relative h-8 w-8 shrink-0 cursor-pointer overflow-hidden rounded-lg border border-line-strong" style={{ background: value }} title={`Pick ${label.toLowerCase()}`}>
        <input type="color" value={value} onChange={(e) => set(e.target.value)} className="absolute inset-0 h-full w-full cursor-pointer opacity-0" />
      </label>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium">{label}</div>
        <div className="text-xs text-muted">{desc}</div>
      </div>
      <input
        value={text}
        onChange={(e) => set(e.target.value.trim())}
        onBlur={() => setText(value)}
        spellCheck={false}
        className={cn("h-8 w-24 rounded-lg border bg-app px-2 font-mono text-xs uppercase outline-none", hexOk(text) ? "border-line-strong focus:border-subtle" : "border-rose-500/60")}
      />
    </div>
  );
}

function CustomEditor() {
  const s = useStore();
  const ct = s.settings.customTheme;
  const apply = (t: CustomTheme) => s.setSetting("customTheme", { base: t.base, colors: { ...t.colors } });
  const activePreset = Object.entries(THEME_PRESETS).find(([, p]) => JSON.stringify(p) === JSON.stringify(ct))?.[0];
  return (
    <Card
      title={tr("Custom colors")}
      description="Change any color. Updates apply instantly across the app."
      actions={
        <div className="flex gap-1">
          <Button size="sm" variant="ghost" icon={ClipboardCopy} onClick={() => navigator.clipboard.writeText(JSON.stringify(ct)).then(() => s.notify("Theme copied. Share it with anyone."))}>
            Copy
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={ClipboardPaste}
            onClick={async () => {
              try {
                const t = JSON.parse(await navigator.clipboard.readText()) as CustomTheme;
                if ((t.base === "dark" || t.base === "light") && THEME_TOKENS.every(([k]) => hexOk(t.colors?.[k] ?? ""))) {
                  apply(t);
                  s.notify("Theme pasted");
                } else s.notify("The clipboard doesn't contain a Tallystone theme");
              } catch {
                s.notify("The clipboard doesn't contain a Tallystone theme");
              }
            }}
          >
            Paste
          </Button>
        </div>
      }
    >
      <div className="pb-3 pt-2">
        <Preview c={ct.colors} className="h-28" />
        <div className="mt-3 flex flex-wrap items-center gap-1.5">
          <span className="mr-1 flex items-center gap-1 text-xs text-muted"><Wand2 size={12} /> Start from</span>
          {Object.entries(THEME_PRESETS).map(([name, p]) => (
            <button
              key={name}
              onClick={() => apply(p)}
              className={cn("press flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-xs transition-colors", activePreset === name ? "border-fg/60 bg-card" : "border-line hover:border-line-strong")}
            >
              <span className="h-3 w-3 rounded-full border border-black/20" style={{ background: p.colors.app }} />
              <span className="-ml-2.5 h-3 w-3 rounded-full border border-black/20" style={{ background: p.colors.accent }} />
              {name}
            </button>
          ))}
        </div>
        <div className="mt-3 flex items-center gap-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-medium">Base</div>
            <div className="text-xs text-muted">Decides scrollbars, date pickers and built-in controls.</div>
          </div>
          <div className="flex rounded-lg border border-line-strong bg-app p-0.5">
            {(["dark", "light"] as const).map((b) => (
              <button key={b} onClick={() => s.setSetting("customTheme", { ...ct, base: b })} className={cn("h-7 rounded-md px-3 text-xs capitalize transition-colors", ct.base === b ? "bg-card text-fg shadow-sm" : "text-muted hover:text-fg")}>
                {b}
              </button>
            ))}
          </div>
        </div>
      </div>
      <div className="border-t border-line">
        {THEME_TOKENS.map(([k, label, desc]) => (
          <ColorRow key={k} token={k} label={label} desc={desc} />
        ))}
      </div>
      <div className="flex justify-end py-3">
        <Button size="sm" variant="ghost" icon={RotateCcw} onClick={() => apply(THEME_PRESETS.Midnight)}>Reset to Midnight</Button>
      </div>
    </Card>
  );
}

export function AppearancePage() {
  const { settings, setSetting } = useStore();
  return (
    <Page icon={Palette} title={tr("Appearance")} description="Pick a theme or design your own, and tune how dense the app feels.">
      <Card title={tr("Language")} description="Menus and common buttons are translated; anything not translated yet stays in English.">
        <div className="flex flex-wrap gap-2 pb-4 pt-1">
          {LANGUAGES.map((l) => (
            <button
              key={l.id}
              onClick={() => l.id !== language() && setLanguage(l.id)}
              className={cn("h-8 rounded-lg border px-3 text-[13px] transition-colors", l.id === language() ? "border-accent bg-accent/10 font-medium" : "border-line text-muted hover:bg-hover/40 hover:text-fg")}
            >
              {l.name}
            </button>
          ))}
        </div>
      </Card>
      <Card title={tr("Theme")}>
        <div className="grid grid-cols-4 gap-3 pb-4 pt-2">
          <ThemeTile id="dark" label={tr("Dark")} icon={Moon} colors={DARK} />
          <ThemeTile id="light" label={tr("Light")} icon={Sun} colors={LIGHT} />
          <ThemeTile id="system" label={tr("System")} icon={Monitor} colors={window.matchMedia("(prefers-color-scheme: dark)").matches ? DARK : LIGHT} />
          <ThemeTile id="custom" label={tr("Custom")} icon={Palette} colors={settings.customTheme.colors} />
        </div>
      </Card>
      {settings.theme === "custom" ? (
        <CustomEditor />
      ) : (
        <Card>
          <Row title="Accent color" desc="Used for progress, selection and highlights.">
            <div className="flex gap-1.5">
              {Object.entries(ACCENTS).map(([k, v]) => (
                <button
                  key={k}
                  title={k}
                  onClick={() => setSetting("accent", k)}
                  style={{ background: v.dark }}
                  className={cn("press flex h-7 w-7 items-center justify-center rounded-full border-2 transition-transform hover:scale-110", settings.accent === k ? "border-fg" : "border-transparent")}
                >
                  {settings.accent === k && <Check size={13} className="anim-pop text-black/70" />}
                </button>
              ))}
            </div>
          </Row>
        </Card>
      )}
      <Card title={tr("Layout")}>
        <Row title="Card density" desc="Compact cards show more per list.">
          <div className="w-56"><Segmented k="density" options={[["comfortable", "Comfortable"], ["compact", "Compact"]]} /></div>
        </Row>
        <Row title="Card badges" desc="Dates, checklist, comment and time badges on cards."><BoolSetting k="showBadges" /></Row>
        <Row title="Reduce motion" desc="Turn off animations and transitions."><BoolSetting k="reduceMotion" /></Row>
      </Card>
    </Page>
  );
}
