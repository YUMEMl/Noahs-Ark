import {
  Check,
  ChevronDown,
  ChevronRight,
  Gauge,
  Plus,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import {
  isPromptPresetActive,
  localizeParamPreset,
  localizePromptPreset,
} from "../../lib/presetLocalization";
import { useChatStore } from "../../store/chatStore";
import type { ModelParams, ParamPreset, ReasoningEffort } from "../../types/llm";
import { SamplingNumberInput } from "../ui/SamplingNumberInput";
import { SelectMenu } from "../ui/SelectMenu";
import {
  DEFAULT_MODEL_PARAMS,
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  parseOptFloat,
  parseOptInt,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

/** スライダーの値を変えるキー。Tab などでフォーカスが移っただけのときは保存しない。 */
const RANGE_ADJUST_KEYS = new Set([
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "ArrowDown",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);

const CONTEXT_LIMIT_STOPS = [4096, 8192, 16384, 32768, 65536, 131072, 262144];

function contextSliderIndex(value: number | null | undefined): number {
  if (!value) return 0;
  let nearestIndex = 0;
  let nearestDistance = Number.POSITIVE_INFINITY;
  CONTEXT_LIMIT_STOPS.forEach((stop, index) => {
    const distance = Math.abs(stop - value);
    if (distance < nearestDistance) {
      nearestDistance = distance;
      nearestIndex = index + 1;
    }
  });
  return nearestIndex;
}

function formatContextLimit(
  value: number | null | undefined,
  lang: "ja" | "en",
): string {
  if (value == null) return tr(lang, "自動", "Auto");
  return value >= 1024
    ? `${Math.round(value / 1024).toLocaleString()}K`
    : value.toLocaleString();
}

export function ParamsTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const updateParams = useChatStore((s) => s.updateParams);
  const setSystemPrompt = useChatStore((s) => s.setSystemPrompt);
  const updatePromptPresets = useChatStore((s) => s.updatePromptPresets);
  const updateParamPresets = useChatStore((s) => s.updateParamPresets);

  const activeParams =
    currentSession?.params ?? config?.defaultParams ?? DEFAULT_MODEL_PARAMS;

  const [systemPromptDraft, setSystemPromptDraft] = useState(
    config?.systemPrompt ?? "",
  );
  const [newPresetName, setNewPresetName] = useState("");
  const [newParamPresetName, setNewParamPresetName] = useState("");
  const [showAdvancedSamplers, setShowAdvancedSamplers] = useState(false);
  const [tempDraft, setTempDraft] = useState(activeParams.temperature);
  const [topPDraft, setTopPDraft] = useState(activeParams.topP);
  const [contextSliderDraft, setContextSliderDraft] = useState(
    contextSliderIndex(activeParams.contextLimit),
  );
  const [stopDraft, setStopDraft] = useState(
    (activeParams.stop ?? []).join("\n"),
  );
  const [grammarDraft, setGrammarDraft] = useState(activeParams.grammar ?? "");
  const [jsonSchemaDraft, setJsonSchemaDraft] = useState(
    activeParams.responseFormatJsonSchema ?? "",
  );
  const [jsonSchemaError, setJsonSchemaError] = useState<string | null>(null);

  useEffect(() => {
    if (!config) return;
    setSystemPromptDraft(config.systemPrompt);
  }, [config]);

  useEffect(() => {
    setTempDraft(activeParams.temperature);
    setTopPDraft(activeParams.topP);
    setContextSliderDraft(contextSliderIndex(activeParams.contextLimit));
    setStopDraft((activeParams.stop ?? []).join("\n"));
    setGrammarDraft(activeParams.grammar ?? "");
    setJsonSchemaDraft(activeParams.responseFormatJsonSchema ?? "");
    setJsonSchemaError(null);
  }, [activeParams]);

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);
  const modelQuickPresets: ParamPreset[] = [
    {
      id: "preset-noahs-ark-recommended",
      name: tr(lang, "Noah’s Ark 9B · 推奨", "Noah’s Ark 9B · recommended"),
      description: tr(
        lang,
        "Temperature 0.60 · Top-P 0.95 · Thinking 有効",
        "Temperature 0.60 · Top-P 0.95 · Thinking on",
      ),
      params: {
        ...DEFAULT_MODEL_PARAMS,
        temperature: 0.6,
        topP: 0.95,
        enableThinking: true,
      },
    },
    {
      id: "preset-noahs-ark-fast",
      name: tr(lang, "Noah’s Ark 9B · 高速", "Noah’s Ark 9B · fast"),
      description: tr(
        lang,
        "Temperature 0.60 · Top-P 0.95 · Thinking 無効",
        "Temperature 0.60 · Top-P 0.95 · Thinking off",
      ),
      params: {
        ...DEFAULT_MODEL_PARAMS,
        temperature: 0.6,
        topP: 0.95,
        enableThinking: false,
      },
    },
  ];
  const allParamPresets = [
    ...modelQuickPresets,
    ...(config.paramPresets ?? []),
  ];

  const patchParams = async (patch: Partial<ModelParams>) => {
    const changed = (Object.keys(patch) as (keyof ModelParams)[]).some(
      (key) => patch[key] !== activeParams[key],
    );
    if (!changed) return;
    if (await updateParams({ ...activeParams, ...patch })) onSavedPulse();
  };

  const handleAddParamPreset = async () => {
    const name = newParamPresetName.trim();
    if (!name) return;
    const p = activeParams;
    const ok = await updateParamPresets([
      ...(config.paramPresets ?? []),
      {
        id: `pp-${Date.now()}`,
        name,
        description: `T:${p.temperature.toFixed(2)} · P:${p.topP.toFixed(2)}${p.dryMultiplier ? ` · DRY:${p.dryMultiplier}` : ""}`,
        params: p,
      },
    ]);
    if (!ok) return;
    setNewParamPresetName("");
    onSavedPulse();
  };

  const handleAddPromptPreset = async () => {
    const name = newPresetName.trim();
    const content = systemPromptDraft.trim();
    if (!name || !content) return;
    const ok = await updatePromptPresets([
      ...config.promptPresets,
      { id: `custom-${Date.now()}`, name, content },
    ]);
    if (!ok) return;
    setNewPresetName("");
    onSavedPulse();
  };

  return (
  <>
    <p className="px-0.5 text-[11.5px]" style={{ color: "var(--text-muted)" }}>
      {tr(
        lang,
        "ここで変えた値は、今のチャットとこれから作るチャットの両方に使われます。インスペクターの「推論」タブと同じ設定です。",
        "Changes here apply to the current chat and to new chats. These are the same settings as the inspector's Inference tab.",
      )}
    </p>
    <GroupSheet
      label={tr(lang, "プリセット", "Presets")}
      action={
        <button
          type="button"
          onClick={async () => {
            const before = activeParams;
            // Undo goes back to this chat even if another one is open by then.
            const sessionId = currentSession?.id;
            if (!(await updateParams(DEFAULT_MODEL_PARAMS))) return;
            onSavedPulse();
            useChatStore.getState().showToast(
              tr(lang, "パラメータを初期値に戻しました", "Parameters reset to defaults"),
              "info",
              {
                action: {
                  label: tr(lang, "元に戻す", "Undo"),
                  run: () => void updateParams(before, sessionId),
                },
              },
            );
          }}
          className={secondaryBtnCls}
          style={{
            borderColor: "var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <RotateCcw className="h-3 w-3" />
          {tr(lang, "初期値", "Defaults")}
        </button>
      }
    >
      <div className="space-y-3 p-3.5">
        <div className="param-presets-grid grid grid-cols-1 gap-2 sm:grid-cols-2">
          {allParamPresets.map((rawPp) => {
            const pp = localizeParamPreset(rawPp, lang);
            const isBuiltIn = pp.id.startsWith("preset-");
            const isActive =
              Math.abs(
                pp.params.temperature - activeParams.temperature,
              ) < 0.005 &&
              Math.abs(pp.params.topP - activeParams.topP) < 0.005 &&
              (pp.params.enableThinking ?? null) ===
                (activeParams.enableThinking ?? null) &&
              (pp.params.dryMultiplier ?? null) ===
                (activeParams.dryMultiplier ?? null);
            return (
              <div
                key={pp.id}
                className="param-preset-option flex items-center justify-between gap-2 rounded-xl border px-3 py-2.5"
                data-active={isActive}
                style={{
                  backgroundColor: isActive
                    ? "var(--nav-active-bg)"
                    : "transparent",
                  borderColor: isActive
                    ? "var(--accent-border)"
                    : "var(--border-subtle)",
                }}
              >
                <button
                  type="button"
                  onClick={() => {
                    void updateParams(pp.params).then((ok) => ok && onSavedPulse());
                  }}
                  className="min-w-0 flex-1 text-left"
                >
                  <div className="flex items-center gap-1.5">
                    <p className="truncate text-xs font-medium">
                      {pp.name}
                    </p>
                    {isActive && (
                      <Check
                        className="h-3 w-3 shrink-0"
                        style={{ color: "var(--accent)" }}
                      />
                    )}
                  </div>
                  <p
                    className="mt-0.5 line-clamp-1 text-[11px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {pp.description}
                  </p>
                </button>
                {!isBuiltIn && (
                  <button
                    type="button"
                    onClick={() =>
                      void updateParamPresets(
                        (config.paramPresets ?? []).filter(
                          (x) => x.id !== pp.id,
                        ),
                      )
                    }
                    className="rounded p-1 hover:text-[var(--danger)]"
                    style={{ color: "var(--text-muted)" }}
                    aria-label={tr(
                      lang,
                      `${pp.name} を削除`,
                      `Delete ${pp.name}`,
                    )}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            );
          })}
        </div>
        <div className="flex gap-2">
          <input
            type="text"
            value={newParamPresetName}
            onChange={(e) => setNewParamPresetName(e.target.value)}
            placeholder={tr(
              lang,
              "現在の設定を新規プリセット名で保存…",
              "Save current settings as a new preset…",
            )}
            className={`${inputCls} flex-1`}
            style={inputStyle}
          />
          <button
            type="button"
            onClick={() => void handleAddParamPreset()}
            disabled={!newParamPresetName.trim()}
            className={secondaryBtnCls}
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <Plus className="h-3.5 w-3.5" />
            {tr(lang, "追加", "Add")}
          </button>
        </div>
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "サンプリング", "Sampling")}>
      <div className="sampling-slider-grid grid grid-cols-1 gap-4 p-4 sm:grid-cols-2">
        <div className="sampling-slider-cell">
          <div className="mb-1.5 flex items-center justify-between text-xs">
            <span className="font-medium">Temperature</span>
            <SamplingNumberInput
              value={tempDraft}
              committedValue={activeParams.temperature}
              min={0}
              max={2}
              step={0.01}
              ariaLabel={tr(
                lang,
                "Temperature を数値で入力",
                "Enter temperature",
              )}
              onPreview={setTempDraft}
              onCommit={(value) => {
                setTempDraft(value);
                void patchParams({ temperature: value });
              }}
            />
          </div>
          <input
            type="range"
            min={0}
            max={2}
            step={0.01}
            value={tempDraft}
            onChange={(e) => setTempDraft(Number(e.target.value))}
            onPointerUp={(e) => {
              const value = Number(e.currentTarget.value);
              setTempDraft(value);
              void patchParams({ temperature: value });
            }}
            onBlur={(e) => {
              const value = Number(e.currentTarget.value);
              if (Math.abs(value - activeParams.temperature) >= 0.0005) {
                void patchParams({ temperature: value });
              }
            }}
            onKeyUp={(e) => {
              if (!RANGE_ADJUST_KEYS.has(e.key)) return;
              const value = Number(e.currentTarget.value);
              setTempDraft(value);
              void patchParams({ temperature: value });
            }}
            aria-label="Temperature"
            style={{
              ["--range-pct" as string]: `${Math.min(100, Math.max(0, (tempDraft / 2) * 100))}%`,
            }}
            className="w-full"
          />
        </div>
        <div className="sampling-slider-cell">
          <div className="mb-1.5 flex items-center justify-between text-xs">
            <span className="font-medium">Top-P</span>
            <SamplingNumberInput
              value={topPDraft}
              committedValue={activeParams.topP}
              min={0.01}
              max={1}
              step={0.01}
              ariaLabel={tr(lang, "Top-P を数値で入力", "Enter Top-P")}
              onPreview={setTopPDraft}
              onCommit={(value) => {
                setTopPDraft(value);
                void patchParams({ topP: value });
              }}
            />
          </div>
          <input
            type="range"
            min={0.01}
            max={1}
            step={0.01}
            value={topPDraft}
            onChange={(e) => setTopPDraft(Number(e.target.value))}
            onPointerUp={(e) => {
              const value = Number(e.currentTarget.value);
              setTopPDraft(value);
              void patchParams({ topP: value });
            }}
            onBlur={(e) => {
              const value = Number(e.currentTarget.value);
              if (Math.abs(value - activeParams.topP) >= 0.0005) {
                void patchParams({ topP: value });
              }
            }}
            onKeyUp={(e) => {
              if (!RANGE_ADJUST_KEYS.has(e.key)) return;
              const value = Number(e.currentTarget.value);
              setTopPDraft(value);
              void patchParams({ topP: value });
            }}
            aria-label="Top-P"
            style={{
              ["--range-pct" as string]: `${Math.min(100, Math.max(0, ((topPDraft - 0.01) / 0.99) * 100))}%`,
            }}
            className="w-full"
          />
        </div>
      </div>

      <div
        className="sampling-fields-grid grid grid-cols-1 gap-3 p-4 sm:grid-cols-3"
        style={hairline}
      >
        <div className="sampling-param-field">
          <label className="mb-1 block text-xs font-medium">
            {tr(lang, "最大トークン数", "Max tokens")}
          </label>
          <input
            type="number"
            min={1}
            defaultValue={activeParams.maxTokens ?? ""}
            key={`mt-${activeParams.maxTokens ?? "auto"}`}
            onBlur={(e) => {
              const v = parseOptInt(e.target.value);
              void patchParams({
                maxTokens: v && v > 0 ? v : null,
              });
            }}
            placeholder={tr(lang, "自動", "Auto")}
            className={`${inputCls} font-mono`}
            style={inputStyle}
          />
        </div>
        <div className="sampling-param-field">
          <label className="mb-1 block text-xs font-medium">
            {tr(lang, "推論の深さ", "Reasoning effort")}
          </label>
          <SelectMenu
            value={activeParams.reasoningEffort ?? ""}
            onChange={(v) => {
              void patchParams({
                reasoningEffort:
                  v === "low" || v === "medium" || v === "high"
                    ? (v as ReasoningEffort)
                    : null,
              });
            }}
            className="w-full"
            options={[
              { value: "", label: tr(lang, "自動", "Auto") },
              { value: "low", label: tr(lang, "低", "Low") },
              { value: "medium", label: tr(lang, "中", "Medium") },
              { value: "high", label: tr(lang, "高", "High") },
            ]}
            ariaLabel={tr(lang, "推論の深さ", "Reasoning effort")}
          />
        </div>
        <div className="sampling-param-field">
          <label className="mb-1 block text-xs font-medium">
            {tr(lang, "Thinking モード", "Thinking mode")}
          </label>
          <SelectMenu
            value={
              activeParams.enableThinking == null
                ? ""
                : activeParams.enableThinking
                  ? "on"
                  : "off"
            }
            onChange={(v) => {
              void patchParams({
                enableThinking:
                  v === "on" ? true : v === "off" ? false : null,
              });
            }}
            className="w-full"
            options={[
              { value: "", label: tr(lang, "モデル既定", "Model default") },
              { value: "on", label: tr(lang, "有効", "On") },
              {
                value: "off",
                label: tr(lang, "無効・高速回答", "Off · faster replies"),
              },
            ]}
            ariaLabel={tr(lang, "Thinking モード", "Thinking mode")}
          />
          <p
            className="mt-1 text-[10px] leading-relaxed"
            style={{ color: "var(--text-muted)" }}
          >
            {tr(
              lang,
              "対応するローカル llama.cpp モデルに適用します。",
              "Applied to compatible local llama.cpp models.",
            )}
          </p>
        </div>
      </div>

      <div className="context-length-control" style={hairline}>
        <div className="context-length-heading">
          <div className="context-length-copy">
            <Gauge className="context-length-icon" aria-hidden="true" />
            <div>
              <div className="context-length-title">
                {tr(lang, "モデルに送る履歴の上限", "Max history sent to the model")}
              </div>
              <p className="context-length-description">
                {tr(
                  lang,
                  "これを超える古い会話は送りません。ローカルサーバーのコンテキスト長（設定 > ローカルサーバー）より大きくしても効果はありません。",
                  "Older messages beyond this are not sent. Setting it above the local server's context length (Settings > Local server) has no effect.",
                )}
              </p>
            </div>
          </div>
          <div className="context-length-value-wrap">
            <span className="context-length-value">
              {formatContextLimit(activeParams.contextLimit, lang)}
            </span>
            <input
              type="number"
              min={512}
              step={1024}
              defaultValue={activeParams.contextLimit ?? ""}
              key={`ctx-${activeParams.contextLimit ?? "auto"}`}
              onBlur={(e) => {
                const v = parseOptInt(e.target.value);
                void patchParams({ contextLimit: v && v >= 512 ? v : null });
              }}
              placeholder={tr(lang, "手動入力", "Custom")}
              aria-label={tr(lang, "履歴の上限をトークン数で入力", "Enter the history limit in tokens")}
              className="context-length-number font-mono"
              style={inputStyle}
            />
          </div>
        </div>
        <input
          type="range"
          min={0}
          max={CONTEXT_LIMIT_STOPS.length}
          step={1}
          value={contextSliderDraft}
          aria-label={tr(lang, "コンテキスト長", "Context length")}
          onChange={(e) => setContextSliderDraft(Number(e.target.value))}
          onPointerUp={(e) => {
            const selectedIndex = Number(e.currentTarget.value);
            const value = CONTEXT_LIMIT_STOPS[selectedIndex - 1] ?? null;
            void patchParams({ contextLimit: value });
          }}
          onBlur={(e) => {
            const selectedIndex = Number(e.currentTarget.value);
            const value = CONTEXT_LIMIT_STOPS[selectedIndex - 1] ?? null;
            if ((activeParams.contextLimit ?? null) !== value) {
              void patchParams({ contextLimit: value });
            }
          }}
          onKeyUp={(e) => {
            if (!RANGE_ADJUST_KEYS.has(e.key)) return;
            const selectedIndex = Number(e.currentTarget.value);
            const value = CONTEXT_LIMIT_STOPS[selectedIndex - 1] ?? null;
            void patchParams({ contextLimit: value });
          }}
          style={{
            ["--range-pct" as string]: `${Math.round((contextSliderDraft / CONTEXT_LIMIT_STOPS.length) * 100)}%`,
          }}
          className="context-length-range"
        />
        <div className="context-length-ticks" aria-hidden="true">
          {[null, ...CONTEXT_LIMIT_STOPS].map((value, index, values) => (
            <span
              key={value ?? "auto"}
              data-edge={
                index === 0 ? "start" : index === values.length - 1 ? "end" : undefined
              }
              data-active={contextSliderDraft === contextSliderIndex(value)}
              style={{ left: `${(index / (values.length - 1)) * 100}%` }}
            >
              {formatContextLimit(value, lang)}
            </span>
          ))}
        </div>
      </div>

      <div className="p-4" style={hairline}>
        <button
          type="button"
          onClick={() => setShowAdvancedSamplers((v) => !v)}
          className="advanced-samplers-toggle flex w-full items-center justify-between text-left"
        >
          <span className="text-xs font-medium">
            {tr(
              lang,
              "詳細なサンプリング設定（Top-K / Min-P / DRY / XTC / GBNF）",
              "Advanced sampling (Top-K / Min-P / DRY / XTC / GBNF)",
            )}
          </span>
          {showAdvancedSamplers ? (
            <ChevronDown
              className="h-4 w-4"
              style={{ color: "var(--text-muted)" }}
            />
          ) : (
            <ChevronRight
              className="h-4 w-4"
              style={{ color: "var(--text-muted)" }}
            />
          )}
        </button>
        <div
          className="accordion-grid"
          data-open={showAdvancedSamplers}
        >
          <div className="accordion-inner">
            <div className="mt-4 space-y-3">
              <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                {(
                  [
                    {
                      label: "Top-K",
                      field: "topK",
                      ph: "40",
                      isInt: true,
                    },
                    {
                      label: "Min-P",
                      field: "minP",
                      ph: "0.05",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "繰り返しペナルティ", "Repeat penalty"),
                      field: "repeatPenalty",
                      ph: "1.06",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "DRY 倍率", "DRY multiplier"),
                      field: "dryMultiplier",
                      ph: "0.8",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "存在ペナルティ", "Presence penalty"),
                      field: "presencePenalty",
                      ph: "0.0",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "頻度ペナルティ", "Frequency penalty"),
                      field: "frequencyPenalty",
                      ph: "0.0",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "XTC 確率", "XTC probability"),
                      field: "xtcProbability",
                      ph: "0.0",
                      isInt: false,
                    },
                    {
                      label: tr(lang, "シード", "Seed"),
                      field: "seed",
                      ph: tr(lang, "自動", "Auto"),
                      isInt: true,
                    },
                  ] as const
                ).map((item) => (
                  <div key={item.field}>
                    <label className="mb-1 block text-[11px] font-medium">
                      {item.label}
                    </label>
                    <input
                      type="number"
                      step={item.isInt ? 1 : 0.05}
                      defaultValue={activeParams[item.field] ?? ""}
                      key={`${item.field}-${activeParams[item.field] ?? "empty"}`}
                      onBlur={(e) => {
                        const val = item.isInt
                          ? parseOptInt(e.target.value)
                          : parseOptFloat(e.target.value);
                        void patchParams({ [item.field]: val });
                      }}
                      placeholder={item.ph}
                      className={`${inputCls} font-mono`}
                      style={inputStyle}
                    />
                  </div>
                ))}
              </div>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-[11px] font-medium">
                    {tr(
                      lang,
                      "Stop Sequences (1行1件)",
                      "Stop sequences (one per line)",
                    )}
                  </label>
                  <textarea
                    rows={2}
                    value={stopDraft}
                    onChange={(e) => setStopDraft(e.target.value)}
                    onBlur={() =>
                      void patchParams({
                        stop: stopDraft
                          .split(/\r?\n/)
                          .map((s) => s.trim())
                          .filter(Boolean)
                          .slice(0, 16),
                      })
                    }
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium">
                    {tr(lang, "出力文法 (GBNF)", "Output grammar (GBNF)")}
                  </label>
                  <textarea
                    rows={2}
                    value={grammarDraft}
                    onChange={(e) => setGrammarDraft(e.target.value)}
                    onBlur={() =>
                      void patchParams({
                        grammar: grammarDraft.trim()
                          ? grammarDraft
                          : null,
                      })
                    }
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium">
                    {tr(
                      lang,
                      "Structured Outputs JSON Schema（ローカル・クラウド両対応）",
                      "Structured outputs JSON schema (local & Cloud)",
                    )}
                  </label>
                  <textarea
                    rows={3}
                    value={jsonSchemaDraft}
                    onChange={(e) => {
                      setJsonSchemaDraft(e.target.value);
                      setJsonSchemaError(null);
                    }}
                    onBlur={() => {
                      const trimmed = jsonSchemaDraft.trim();
                      if (!trimmed) {
                        setJsonSchemaError(null);
                        void patchParams({ responseFormatJsonSchema: null });
                        return;
                      }
                      try {
                        const parsed: unknown = JSON.parse(trimmed);
                        if (
                          !parsed ||
                          typeof parsed !== "object" ||
                          Array.isArray(parsed)
                        ) {
                          setJsonSchemaError(
                            tr(
                              lang,
                              "JSON Schema オブジェクト ({...}) を指定してください",
                              "Specify a JSON Schema object ({...})",
                            ),
                          );
                          return;
                        }
                        setJsonSchemaError(null);
                        void patchParams({ responseFormatJsonSchema: trimmed });
                      } catch {
                        setJsonSchemaError(
                          tr(
                            lang,
                            "有効な JSON 構文ではありません",
                            "Invalid JSON syntax",
                          ),
                        );
                      }
                    }}
                    placeholder='{"type":"object","properties":{"summary":{"type":"string"}},"required":["summary"]}'
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                  {jsonSchemaError && (
                    <p className="mt-1 text-[10.5px] text-[var(--danger)]">
                      {jsonSchemaError}
                    </p>
                  )}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "システムプロンプト", "System prompt")}>
      <div className="system-prompt-editor space-y-3 p-4">
        <textarea
          rows={4}
          value={systemPromptDraft}
          onChange={(e) => setSystemPromptDraft(e.target.value)}
          onBlur={() => {
            if (systemPromptDraft !== config.systemPrompt) {
              void setSystemPrompt(systemPromptDraft).then((ok) => ok && onSavedPulse());
            }
          }}
          className={inputCls}
          style={inputStyle}
        />
        <div className="flex gap-2">
          <input
            type="text"
            value={newPresetName}
            onChange={(e) => setNewPresetName(e.target.value)}
            placeholder={tr(
              lang,
              "テンプレート名で保存…",
              "Save as template name…",
            )}
            className={`${inputCls} flex-1`}
            style={inputStyle}
          />
          <button
            type="button"
            onClick={() => void handleAddPromptPreset()}
            disabled={
              !newPresetName.trim() || !systemPromptDraft.trim()
            }
            className={secondaryBtnCls}
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <Plus className="h-3.5 w-3.5" />
            {tr(lang, "追加", "Add")}
          </button>
        </div>
      </div>
      <div className="prompt-preset-list">
      {config.promptPresets.map((rawPreset) => {
        const preset = localizePromptPreset(rawPreset, lang);
        const active = isPromptPresetActive(config.systemPrompt, rawPreset);
        return (
          <div
            key={preset.id}
            className="prompt-preset-row flex items-center justify-between gap-2 px-3 py-2"
            data-active={active}
            style={hairline}
          >
            <button
              type="button"
              onClick={() => {
                setSystemPromptDraft(preset.content);
                void setSystemPrompt(preset.content).then((ok) => ok && onSavedPulse());
              }}
              className="prompt-preset-select flex min-w-0 flex-1 items-center gap-2.5 rounded-lg px-2 py-2 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
            >
              <span
                className="h-1.5 w-1.5 shrink-0 rounded-full"
                style={{
                  backgroundColor: active
                    ? "var(--accent)"
                    : "transparent",
                }}
              />
              <div className="min-w-0 flex-1">
                <span className="text-xs font-medium">
                  {preset.name}
                </span>
                <p
                  className="truncate text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {preset.content}
                </p>
              </div>
            </button>
            <button
              type="button"
              onClick={() =>
                void updatePromptPresets(
                  config.promptPresets.filter(
                    (p) => p.id !== preset.id,
                  ),
                )
              }
              className="rounded p-1.5 hover:text-[var(--danger)]"
              style={{ color: "var(--text-muted)" }}
              aria-label={tr(
                lang,
                `${preset.name} を削除`,
                `Delete ${preset.name}`,
              )}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </button>
          </div>
        );
      })}
      </div>
    </GroupSheet>
  </>
  );
}
