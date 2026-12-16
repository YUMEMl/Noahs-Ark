import { useEffect, useRef, useState } from "react";
import {
  formatSamplingValue,
  parseClampedFloat,
} from "../../lib/settingsUtils";

export interface SamplingNumberInputProps {
  /** Current displayed value (may track live slider drag). */
  value: number;
  /** Persisted value to revert to on Escape or invalid empty input. */
  committedValue: number;
  min: number;
  max: number;
  step?: number;
  ariaLabel: string;
  className?: string;
  onPreview?: (value: number) => void;
  onCommit: (value: number) => void;
}

/**
 * Inline manual numeric input paired with sampling sliders (Temperature / Top-P).
 * Supports free decimal typing, Japanese full-width digits, Enter commit,
 * Escape revert, and ArrowUp/ArrowDown stepping.
 */
export function SamplingNumberInput({
  value,
  committedValue,
  min,
  max,
  step = 0.01,
  ariaLabel,
  className = "sampling-slider-input",
  onPreview,
  onCommit,
}: SamplingNumberInputProps) {
  const [focused, setFocused] = useState(false);
  const [text, setText] = useState(() => formatSamplingValue(value));
  const skipNextBlurRef = useRef(false);

  useEffect(() => {
    if (!focused) {
      setText(formatSamplingValue(value));
    }
  }, [value, focused]);

  const commitCurrentText = (raw: string) => {
    const parsed = parseClampedFloat(raw, min, max);
    if (parsed === null) {
      setText(formatSamplingValue(committedValue));
      onPreview?.(committedValue);
      return;
    }
    setText(formatSamplingValue(parsed));
    onPreview?.(parsed);
    if (Math.abs(parsed - committedValue) >= 0.0005) {
      onCommit(parsed);
    }
  };

  return (
    <input
      type="text"
      inputMode="decimal"
      value={text}
      aria-label={ariaLabel}
      className={className}
      onFocus={(e) => {
        setFocused(true);
        e.currentTarget.select();
      }}
      onChange={(e) => {
        const next = e.target.value;
        setText(next);
        const parsed = parseClampedFloat(next, min, max);
        if (parsed !== null) {
          onPreview?.(parsed);
        }
      }}
      onBlur={() => {
        setFocused(false);
        if (skipNextBlurRef.current) {
          skipNextBlurRef.current = false;
          return;
        }
        commitCurrentText(text);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          skipNextBlurRef.current = true;
          commitCurrentText(text);
          e.currentTarget.blur();
          return;
        }
        if (e.key === "Escape") {
          e.preventDefault();
          skipNextBlurRef.current = true;
          setText(formatSamplingValue(committedValue));
          onPreview?.(committedValue);
          e.currentTarget.blur();
          return;
        }
        if (e.key === "ArrowUp" || e.key === "ArrowDown") {
          e.preventDefault();
          const delta = (e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? step * 10 : step);
          const base = parseClampedFloat(text, min, max) ?? committedValue;
          const next = parseClampedFloat(String(base + delta), min, max) ?? committedValue;
          setText(formatSamplingValue(next));
          onPreview?.(next);
          if (Math.abs(next - committedValue) >= 0.0005) {
            onCommit(next);
          }
        }
      }}
    />
  );
}
