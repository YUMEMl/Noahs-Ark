import { Check, ChevronDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";

export interface SelectMenuOption {
  value: string;
  label: string;
  description?: string;
  badge?: string;
  disabled?: boolean;
}

interface SelectMenuProps {
  value: string;
  options: SelectMenuOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  size?: "sm" | "md";
  align?: "left" | "right";
  direction?: "down" | "up";
  className?: string;
  menuClassName?: string;
  ariaLabel?: string;
  title?: string;
}

/**
 * テーマに合わせて描く選択メニュー。WebView2 標準の <select> の一覧はテーマ色に追従しないため自前で描く。
 */
export function SelectMenu({
  value,
  options,
  onChange,
  placeholder = "Select...",
  disabled = false,
  size = "md",
  align = "left",
  direction = "down",
  className = "",
  menuClassName = "",
  ariaLabel,
  title,
}: SelectMenuProps) {
  const [open, setOpen] = useState(false);
  const [focusIdx, setFocusIdx] = useState(-1);
  const rootRef = useRef<HTMLDivElement | null>(null);

  const selectedOption = options.find((o) => o.value === value);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        // 一覧を閉じるだけにする（設定画面を閉じる Esc とは別）
        e.preventDefault();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const handleToggle = () => {
    if (disabled) return;
    setOpen((prev) => {
      const next = !prev;
      if (next) {
        const idx = options.findIndex((o) => o.value === value && !o.disabled);
        setFocusIdx(idx >= 0 ? idx : 0);
      }
      return next;
    });
  };

  const handleTriggerKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) {
        setOpen(true);
        const idx = options.findIndex((o) => o.value === value && !o.disabled);
        setFocusIdx(idx >= 0 ? idx : 0);
        return;
      }
      const step = e.key === "ArrowDown" ? 1 : -1;
      setFocusIdx((cur) => {
        if (options.length === 0) return -1;
        let next = cur;
        for (let tries = 0; tries < options.length; tries += 1) {
          next = (next + step + options.length) % options.length;
          if (!options[next]?.disabled) return next;
        }
        return cur;
      });
    } else if (e.key === "Enter" || e.key === " ") {
      if (open && focusIdx >= 0 && options[focusIdx] && !options[focusIdx].disabled) {
        e.preventDefault();
        onChange(options[focusIdx].value);
        setOpen(false);
      }
    }
  };

  const heightCls = size === "sm" ? "h-7 px-2.5 text-[11.5px]" : "h-8 px-3 text-xs";

  return (
    <div ref={rootRef} className={`relative inline-block ${className}`}>
      <button
        type="button"
        disabled={disabled}
        onClick={handleToggle}
        onKeyDown={handleTriggerKeyDown}
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-haspopup="listbox"
        title={title}
        className={`ui-select-trigger flex w-full items-center justify-between gap-2 rounded-lg border text-left transition-colors duration-100 disabled:cursor-not-allowed disabled:opacity-45 ${heightCls}`}
        style={{
          backgroundColor: "var(--bg-input)",
          borderColor: open ? "var(--accent-border)" : "var(--border-strong)",
          color: selectedOption ? "var(--text-primary)" : "var(--text-muted)",
        }}
      >
        <span className="truncate font-medium">
          {selectedOption ? selectedOption.label : placeholder}
        </span>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 transition-transform duration-100 ${
            open ? "rotate-180" : ""
          }`}
          style={{ color: "var(--text-muted)" }}
        />
      </button>

      {open && (
        <div
          role="listbox"
          className={`ui-popover animate-popover-in absolute z-50 max-h-64 min-w-[180px] w-full overflow-y-auto p-1 ${
            direction === "up" ? "bottom-full mb-1.5" : "top-full mt-1.5"
          } ${align === "right" ? "right-0" : "left-0"} ${menuClassName}`}
        >
          {options.map((opt, idx) => {
            const isSelected = opt.value === value;
            const isFocused = idx === focusIdx;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={isSelected}
                disabled={opt.disabled}
                onMouseEnter={() => setFocusIdx(idx)}
                onClick={() => {
                  if (opt.disabled) return;
                  onChange(opt.value);
                  setOpen(false);
                }}
                className="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors duration-75 disabled:cursor-not-allowed disabled:opacity-40"
                style={{
                  backgroundColor:
                    isSelected || isFocused ? "var(--nav-active-bg)" : undefined,
                  color: isSelected
                    ? "var(--text-primary)"
                    : "var(--text-secondary)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-1.5">
                    <span className="truncate text-[12px] font-medium">
                      {opt.label}
                    </span>
                    {opt.badge && (
                      <span
                        className="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                        style={{
                          backgroundColor: "var(--nav-active-bg)",
                          color: "var(--text-muted)",
                        }}
                      >
                        {opt.badge}
                      </span>
                    )}
                  </div>
                  {opt.description && (
                    <div
                      className="mt-0.5 truncate text-[10.5px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {opt.description}
                    </div>
                  )}
                </div>
                {isSelected && (
                  <Check
                    className="h-3.5 w-3.5 shrink-0"
                    style={{ color: "var(--accent)" }}
                  />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
