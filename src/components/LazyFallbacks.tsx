/**
 * Suspense fallbacks for lazily loaded panels.
 *
 * They reproduce each panel's outer frame (background, nav rail, heading,
 * tab strip) so the first open never shows an empty white rectangle while the
 * chunk is still being evaluated. Content is a few static placeholder bars —
 * no shimmer, so they stay calm under prefers-reduced-motion as well.
 */

function Bar({ className }: { className: string }) {
  return (
    <div
      className={`rounded-md ${className}`}
      style={{ backgroundColor: "var(--bg-muted)" }}
    />
  );
}

export function SettingsFallback() {
  return (
    <div
      className="flex min-h-0 flex-1 overflow-hidden"
      style={{ backgroundColor: "var(--bg-app)" }}
      aria-busy="true"
    >
      <div
        className="settings-sidebar flex w-[240px] shrink-0 flex-col gap-2 px-4 py-5"
        style={{ backgroundColor: "var(--bg-sidebar)" }}
      >
        {Array.from({ length: 8 }, (_, i) => (
          <Bar key={i} className="h-7 w-full opacity-70" />
        ))}
      </div>
      <div className="min-w-0 flex-1 px-6 py-6">
        <div className="mx-auto max-w-[760px] space-y-3">
          <Bar className="h-4 w-40" />
          <Bar className="h-48 w-full" />
          <Bar className="h-4 w-32" />
          <Bar className="h-28 w-full" />
        </div>
      </div>
    </div>
  );
}

export function DrawerFallback() {
  return (
    <div
      className="right-drawer flex h-full w-full flex-col gap-3 px-3 py-3"
      style={{ backgroundColor: "var(--bg-sidebar)" }}
      aria-busy="true"
    >
      <Bar className="h-4 w-24" />
      <Bar className="h-8 w-full rounded-xl" />
      <Bar className="h-24 w-full rounded-xl" />
      <Bar className="h-9 w-full" />
      <Bar className="h-9 w-full" />
    </div>
  );
}
