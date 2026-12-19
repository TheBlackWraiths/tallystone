import { ChevronLeft, ChevronRight, ExternalLink, ImageIcon, X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { attachmentUrl, useImage } from "../../lib/images";
import { cn } from "../../lib/utils";
import { useEscapeLayer } from "./index";

export interface ViewerImage {
  id: number;
  name: string;
}

/** Full-window picture viewer: arrows or ←/→ step through the card's pictures, Esc closes. */
export function ImageViewer({ images, start, onClose, onOpenFile, onMakeCover, coverId }: {
  images: ViewerImage[];
  start: number;
  onClose: () => void;
  onOpenFile?: (id: number) => void;
  onMakeCover?: (id: number) => void;
  coverId?: number | null;
}) {
  const [i, setI] = useState(Math.min(Math.max(0, start), images.length - 1));
  const cur = images[i];
  const many = images.length > 1;
  const step = (d: number) => setI((x) => (x + d + images.length) % images.length);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight" && many) step(1);
      else if (e.key === "ArrowLeft" && many) step(-1);
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [many, images.length]);
  // Escape closes the viewer, not the card window behind it.
  useEscapeLayer(true, onClose, "float");
  if (!cur) return null;
  return createPortal(
    <div role="dialog" aria-modal="true" aria-label={cur.name} className="anim-fade fixed inset-0 z-[70] flex flex-col bg-black/85 backdrop-blur-sm" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="flex items-center gap-3 px-5 py-3 text-white/90">
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium">
          {cur.name}
          {many && <span className="ml-2 text-white/50">{i + 1} of {images.length}</span>}
        </span>
        {onMakeCover && (
          <button
            onClick={() => onMakeCover(cur.id)}
            disabled={coverId === cur.id}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-xs text-white/80 hover:bg-white/10 hover:text-white disabled:opacity-50 disabled:hover:bg-transparent"
          >
            <ImageIcon size={14} /> {coverId === cur.id ? "Cover" : "Make cover"}
          </button>
        )}
        {onOpenFile && (
          <button onClick={() => onOpenFile(cur.id)} className="inline-flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-xs text-white/80 hover:bg-white/10 hover:text-white">
            <ExternalLink size={14} /> Open file
          </button>
        )}
        <button onClick={onClose} aria-label="Close" className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-white/80 hover:bg-white/10 hover:text-white">
          <X size={18} />
        </button>
      </div>
      <div className="relative flex min-h-0 flex-1 items-center justify-center px-16 pb-4" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
        <Picture key={cur.id} id={cur.id} name={cur.name} />
        {many && (
          <>
            <NavButton side="left" onClick={() => step(-1)} />
            <NavButton side="right" onClick={() => step(1)} />
          </>
        )}
      </div>
      {many && (
        <div className="flex justify-center gap-2 overflow-x-auto px-5 pb-4">
          {images.map((m, n) => (
            <Thumb key={m.id} id={m.id} active={n === i} onClick={() => setI(n)} />
          ))}
        </div>
      )}
    </div>,
    document.body,
  );
}

function Picture({ id, name }: { id: number; name: string }) {
  const src = useImage(() => attachmentUrl(id), `a${id}`);
  if (!src) return <div className="shimmer h-64 w-96 max-w-full rounded-xl" />;
  return <img src={src} alt={name} draggable={false} className="anim-pop max-h-full max-w-full rounded-lg object-contain shadow-2xl" />;
}

function Thumb({ id, active, onClick }: { id: number; active: boolean; onClick: () => void }) {
  const src = useImage(() => attachmentUrl(id), `a${id}`);
  return (
    <button onClick={onClick} className={cn("h-14 w-20 shrink-0 overflow-hidden rounded-md border-2 bg-white/5 transition", active ? "border-white" : "border-transparent opacity-60 hover:opacity-100")}>
      {src ? <img src={src} alt="" className="h-full w-full object-cover" /> : <div className="shimmer h-full w-full" />}
    </button>
  );
}

function NavButton({ side, onClick }: { side: "left" | "right"; onClick: () => void }) {
  const Icon = side === "left" ? ChevronLeft : ChevronRight;
  return (
    <button
      onClick={onClick}
      aria-label={side === "left" ? "Previous picture" : "Next picture"}
      className={cn(
        "absolute top-1/2 flex h-11 w-11 -translate-y-1/2 items-center justify-center rounded-full bg-white/10 text-white transition hover:scale-105 hover:bg-white/20",
        side === "left" ? "left-4" : "right-4",
      )}
    >
      <Icon size={22} />
    </button>
  );
}

/** Small preview of an attached picture. */
export function AttachmentThumb({ id, className }: { id: number; className?: string }) {
  const src = useImage(() => attachmentUrl(id), `a${id}`);
  return src ? <img src={src} alt="" draggable={false} className={cn("anim-fade bg-hover object-cover", className)} /> : <div className={cn("shimmer", className)} />;
}
