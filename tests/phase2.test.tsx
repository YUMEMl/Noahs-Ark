import { describe, expect, test } from "bun:test";
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { Disclosure, RadioRow } from "../src/components/settings/shared";
import { DEFAULT_MODEL_PARAMS } from "../src/components/settings/shared";
import { SegmentedControl } from "../src/components/ui/SegmentedControl";
import { SETTINGS_NAV_ENTRIES, SETTINGS_NAV_GROUPS } from "../src/lib/settingsNav";
import { findMatchingParamPreset } from "../src/lib/settingsUtils";

const render = (el: ReactElement) => renderToStaticMarkup(el);

describe("findMatchingParamPreset", () => {
  const presets = [
    { id: "a", params: { ...DEFAULT_MODEL_PARAMS, temperature: 0.2 } },
    { id: "b", params: { ...DEFAULT_MODEL_PARAMS, temperature: 0.7, stop: ["</s>"] } },
  ];

  test("finds the preset whose values all match, comparing arrays by content", () => {
    const current = { ...DEFAULT_MODEL_PARAMS, temperature: 0.7, stop: ["</s>"] };
    expect(findMatchingParamPreset(current, presets)?.id).toBe("b");
  });

  test("treats undefined and null as the same unset value", () => {
    const current = {
      ...DEFAULT_MODEL_PARAMS,
      temperature: 0.2,
      seed: undefined,
    } as unknown as typeof DEFAULT_MODEL_PARAMS;
    expect(findMatchingParamPreset(current, presets)?.id).toBe("a");
  });

  test("returns null for custom values or missing params", () => {
    expect(findMatchingParamPreset({ ...DEFAULT_MODEL_PARAMS, temperature: 0.45 }, presets)).toBeNull();
    expect(findMatchingParamPreset(null, presets)).toBeNull();
  });
});

describe("shared selection parts expose radio semantics", () => {
  test("SegmentedControl marks only the current value as checked", () => {
    const html = render(
      <SegmentedControl
        value="md"
        ariaLabel="Text size"
        onChange={() => {}}
        options={[
          { value: "sm", label: "Small" },
          { value: "md", label: "Medium" },
        ]}
      />,
    );
    expect(html).toContain('role="radiogroup"');
    expect(html.match(/aria-checked="true"/g)?.length).toBe(1);
    expect(html).toContain('aria-checked="true">Medium');
  });

  test("RadioRow is a radio with a checked state", () => {
    const html = render(<RadioRow selected onSelect={() => {}} title="Ask" />);
    expect(html).toContain('role="radio"');
    expect(html).toContain('aria-checked="true"');
  });

  test("Disclosure hides its content until opened", () => {
    const closed = render(
      <Disclosure summary="Advanced">
        <span>secret flag</span>
      </Disclosure>,
    );
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).not.toContain("secret flag");
    const open = render(
      <Disclosure summary="Advanced" defaultOpen>
        <span>secret flag</span>
      </Disclosure>,
    );
    expect(open).toContain("secret flag");
  });
});

describe("settings navigation", () => {
  test("every page belongs to a listed group and ids are unique", () => {
    const groups = new Set(SETTINGS_NAV_GROUPS.map((g) => g.ja));
    const ids = SETTINGS_NAV_ENTRIES.map((e) => e.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const entry of SETTINGS_NAV_ENTRIES) {
      expect(groups.has(entry.group)).toBe(true);
    }
    // 1 項目だけのグループを作らない
    for (const g of SETTINGS_NAV_GROUPS) {
      expect(SETTINGS_NAV_ENTRIES.filter((e) => e.group === g.ja).length).toBeGreaterThan(1);
    }
  });

  test("the local server has its own page, separate from Connection & API", () => {
    expect(SETTINGS_NAV_ENTRIES.some((e) => e.id === "server")).toBe(true);
  });
});
