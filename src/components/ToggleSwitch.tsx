interface ToggleSwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  ariaLabel?: string;
}

/**
 * Native toggle switch with 150ms snappy knob easing.
 */
export function ToggleSwitch({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
}: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-[20px] w-[36px] shrink-0 items-center rounded-full border transition-colors duration-150 disabled:cursor-not-allowed disabled:opacity-40"
      style={{
        transitionTimingFunction: "var(--ease-snappy)",
        backgroundColor: checked ? "var(--accent)" : "var(--slider-track)",
        borderColor: checked ? "transparent" : "var(--border-subtle)",
      }}
    >
      <span
        className="pointer-events-none block h-[14px] w-[14px] rounded-full transition-transform duration-150"
        style={{
          transitionTimingFunction: "var(--ease-snappy)",
          backgroundColor: checked ? "var(--accent-fg)" : "var(--text-primary)",
          transform: checked ? "translateX(18px)" : "translateX(2px)",
        }}
      />
    </button>
  );
}
