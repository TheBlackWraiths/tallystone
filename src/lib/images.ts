//! Image helpers: resizing before upload, and cached loading of stored images.
import { api } from "./api";

/** Shrink an image file to fit within `max` px and return a JPEG/WebP data URL. */
export async function shrinkImage(file: File, max = 2560, quality = 0.85): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((res, rej) => {
      const i = new Image();
      i.onload = () => res(i);
      i.onerror = () => rej(new Error("That file isn't an image we can read"));
      i.src = url;
    });
    const scale = Math.min(1, max / Math.max(img.width, img.height));
    const c = document.createElement("canvas");
    c.width = Math.round(img.width * scale);
    c.height = Math.round(img.height * scale);
    c.getContext("2d")!.drawImage(img, 0, 0, c.width, c.height);
    return c.toDataURL("image/jpeg", quality);
  } finally {
    URL.revokeObjectURL(url);
  }
}

const cache = new Map<string, Promise<string>>();

/** Bumped when synced files finish downloading, so images that failed retry. */
let rev = 0;
const subs = new Set<() => void>();
export function blobsChanged() {
  rev++;
  for (const k of [...cache.keys()]) if (k.startsWith("a")) cache.delete(k);
  subs.forEach((f) => f());
}

/** Load a stored file (by hash) once and reuse it. */
export function blobUrl(hash: string): Promise<string> {
  let p = cache.get(hash);
  if (!p) {
    p = api.getBlob(hash);
    p.catch(() => cache.delete(hash));
    cache.set(hash, p);
  }
  return p;
}

/** Load an attachment image once and reuse it. */
export function attachmentUrl(id: number): Promise<string> {
  const key = `a${id}`;
  let p = cache.get(key);
  if (!p) {
    p = api.attachmentImage(id);
    p.catch(() => cache.delete(key));
    cache.set(key, p);
  }
  return p;
}

import { useEffect, useState } from "react";

/** React hook: resolves a cached image loader; null while loading or on error. */
export function useImage(load: (() => Promise<string>) | null, key: string): string | null {
  const [src, setSrc] = useState<string | null>(null);
  const [r, setR] = useState(rev);
  useEffect(() => {
    const f = () => setR(rev);
    subs.add(f);
    return () => {
      subs.delete(f);
    };
  }, []);
  useEffect(() => {
    if (!load) return setSrc(null);
    let live = true;
    load().then((u) => live && setSrc(u)).catch(() => live && setSrc(null));
    return () => {
      live = false;
    };
  }, [key, r]);
  return src;
}
