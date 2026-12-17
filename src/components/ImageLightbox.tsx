import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { create } from "zustand";
import { resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";
import { useOverlay } from "../lib/overlayStack";

export interface LightboxImage {
  src: string;
  alt: string;
}

interface LightboxState {
  images: LightboxImage[];
  index: number;
  open: (images: LightboxImage[], index?: number) => void;
  close: () => void;
  step: (delta: number) => void;
}

/**
 * Tiny standalone store so any thumbnail (composer, sent message, markdown)
 * can open the viewer without threading props through the chat tree.
 */
export const useLightbox = create<LightboxState>((set, get) => ({
  images: [],
  index: 0,
  open: (images, index = 0) =>
    set({
      images,
      index: Math.min(Math.max(0, index), Math.max(0, images.length - 1)),
    }),
  close: () => set({ images: [], index: 0 }),
  step: (delta) => {
    const { images, index } = get();
    if (images.length < 2) return;
    set({ index: (index + delta + images.length) % images.length });
  },
}));

export function openImageLightbox(images: LightboxImage[], index = 0) {
  if (images.length === 0) return;
  useLightbox.getState().open(images, index);
}

/** Full-window image viewer. Esc / backdrop click closes, ←/→ switch images. */
export function ImageLightbox() {
  const images = useLightbox((s) => s.images);
  const index = useLightbox((s) => s.index);
  const close = useLightbox((s) => s.close);
  const step = useLightbox((s) => s.step);
  const lang = useChatStore((s) => resolveLanguage(s.config?.ui.language));
  const closeRef = useRef<HTMLButtonElement | null>(null);
  const isOpen = images.length > 0;

  // Esc closes the lightbox only when nothing (such as the right-click menu) is open above it.
  // Backdrop clicks are handled by the backdrop's own onClick.
  const isTopmost = useOverlay(isOpen, close, { closeOnOutsideClick: false });

  useEffect(() => {
    if (!isOpen) return;
    const previouslyFocused = document.activeElement as HTMLElement | null;
    closeRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (!isTopmost()) return;
      if (e.key === "ArrowRight") {
        e.preventDefault();
        step(1);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        step(-1);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      previouslyFocused?.focus?.();
    };
  }, [isOpen, step, isTopmost]);

  if (!isOpen) return null;
  const current = images[index];
  const multiple = images.length > 1;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={current.alt}
      className="lightbox-backdrop fixed inset-0 z-[80] flex flex-col items-center justify-center p-8"
      onClick={close}
    >
      <button
        ref={closeRef}
        type="button"
        onClick={close}
        className="lightbox-control absolute right-4 top-14"
        aria-label={tr(lang, "閉じる", "Close")}
        title="Esc"
      >
        <X className="h-4 w-4" />
      </button>

      {multiple && (
        <>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              step(-1);
            }}
            className="lightbox-control absolute left-4 top-1/2 -translate-y-1/2"
            aria-label={tr(lang, "前の画像", "Previous image")}
          >
            <ChevronLeft className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              step(1);
            }}
            className="lightbox-control absolute right-4 top-1/2 -translate-y-1/2"
            aria-label={tr(lang, "次の画像", "Next image")}
          >
            <ChevronRight className="h-4 w-4" />
          </button>
        </>
      )}

      <img
        key={`${current.src}-${index}`}
        src={current.src}
        alt={current.alt}
        onClick={(e) => e.stopPropagation()}
        className="lightbox-image max-h-[calc(100%-3rem)] max-w-full rounded-lg object-contain"
      />
      <div className="lightbox-caption mt-3 max-w-full truncate text-xs">
        {current.alt}
        {multiple && ` (${index + 1}/${images.length})`}
      </div>
    </div>
  );
}
