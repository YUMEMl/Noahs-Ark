/**
 * Recomputes the equations a model writes in its answer ("3480*27 + 1800 = 92900") and reports
 * the ones that do not add up. Small local models often set up the right formula and then get
 * the final arithmetic wrong.
 *
 * It only reports what it can read in full. Anything ambiguous (variables, powers, mixed units,
 * remainders, a formula cut by text) is skipped, because a wrong warning is worse than none.
 */
export interface ArithmeticMismatch {
  /** The formula as written in the answer. */
  expression: string;
  /** The result the answer gives, with its unit. */
  stated: string;
  /** The recomputed result, in percent when `percent` is set. */
  actual: number;
  /** The answer gives its result as a percentage. */
  percent: boolean;
}

const MAX_TEXT_CHARS = 200_000;
const MAX_LINE_CHARS = 2_000;
const MAX_EXPRESSION_TOKENS = 200;

const SCALES: Record<string, number> = {
  千: 1e3,
  万: 1e4,
  百万: 1e6,
  億: 1e8,
  兆: 1e12,
};

/** Units that convert into each other, so "1時間 + 30分" is not 31 of anything. */
const CONVERTIBLE_UNIT =
  /^(?:年|[ヶか]月|カ月|週間?|日|時間|分|秒|km|cm|mm|m|kg|mg|g|ml|mL|L|KB|MB|GB|TB)$/;

/** Marks that tie a number to the one before or after it: "2·3", "1〜3", "5 ± 1". */
const JOINS_NUMBERS = /^[·⋅∙・･〜～~±∓]$/;

const NUMBER = /^(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?/;
const UNIT =
  /^(百万|千|万|億|兆)?(円|ドル|個|人|名|本|枚|台|件|回|冊|点|ポイント|倍|歳|年|[ヶか]月|カ月|週間?|日|時間|分|秒|(?:km|cm|mm|kg|mg|ml|mL|KB|MB|GB|TB|m|g|L)(?![A-Za-z]))?/;

type Token =
  | {
      kind: "num";
      value: number;
      /** Size of one step in the last written digit. */
      step: number;
      scale: number;
      percent: boolean;
      unit: string;
      start: number;
      end: number;
    }
  | { kind: "op" | "open" | "close" | "eq" | "other"; text: string; start: number; end: number };

const OPERATORS: Record<string, string> = {
  "+": "+",
  "＋": "+",
  "-": "-",
  "−": "-",
  "–": "-",
  "*": "*",
  "×": "*",
  "/": "/",
  "÷": "/",
};

/** Drop code blocks, and the Markdown and LaTeX marks that would split an equation. */
function readableLines(text: string): string[] {
  const lines: string[] = [];
  let fence: string | null = null;
  // Column where the text of the current list item starts: indented code is 4 columns deeper
  let listColumn = 0;
  let afterBlank = true;
  let indentedCode = false;
  for (const raw of text.slice(0, MAX_TEXT_CHARS).split(/\r?\n/)) {
    const mark = /^\s*(`{3,}|~{3,})/.exec(raw)?.[1];
    if (mark) {
      if (!fence) fence = mark;
      else if (mark[0] === fence[0] && mark.length >= fence.length) fence = null;
      lines.push("");
      continue;
    }
    if (fence || raw.length > MAX_LINE_CHARS) {
      lines.push("");
      continue;
    }
    const expanded = raw.replace(/^[ \t]+/, (space) => space.replace(/\t/g, "    "));
    const indent = expanded.search(/\S/);
    if (indent < 0) {
      afterBlank = true;
      lines.push("");
      continue;
    }
    indentedCode = indent >= listColumn + 4 && (afterBlank || indentedCode);
    if (indentedCode) {
      afterBlank = false;
      lines.push("");
      continue;
    }
    const marker = /^\s*(?:[-*+•]|\d+[.)])\s+/.exec(expanded)?.[0];
    if (marker) listColumn = marker.length;
    else if (afterBlank && indent < listColumn) listColumn = indent < 2 ? 0 : indent;
    afterBlank = false;
    lines.push(
      raw
        .replace(/^\s*(?:[-*+•]|\d+[.)])\s+/, "")
        .replace(/\\(?:times|cdot)(?![A-Za-z])/g, "×")
        .replace(/\\div(?![A-Za-z])/g, "÷")
        .replace(/\\approx(?![A-Za-z])/g, "≈")
        .replace(/\\%/g, "%")
        .replace(/\\[,;! ]/g, " ")
        // Bold marks, but not the power operator in "2**3"
        .replace(/\*\*/g, (_mark, at: number, s: string) =>
          /[\d)]\s*$/.test(s.slice(0, at)) && /^\s*[-(\d]/.test(s.slice(at + 2)) ? "^" : "",
        )
        .replace(/[`$¥￥€£]/g, ""),
    );
  }
  return lines;
}

function tokenize(line: string): Token[] {
  const tokens: Token[] = [];
  let i = 0;
  while (i < line.length) {
    const rest = line.slice(i);
    const ch = line[i];
    if (/\s/.test(ch)) {
      i += 1;
      continue;
    }
    const start = i;
    const digits = NUMBER.exec(rest)?.[0];
    if (digits) {
      i += digits.length;
      const unit = UNIT.exec(line.slice(i));
      const scale = unit?.[1] ? SCALES[unit[1]] : 1;
      i += unit?.[0].length ?? 0;
      const percent = /^\s?[%％]/.exec(line.slice(i));
      i += percent?.[0].length ?? 0;
      const factor = scale * (percent ? 0.01 : 1);
      const decimals = digits.split(".")[1]?.length ?? 0;
      tokens.push({
        kind: "num",
        value: Number(digits.replace(/,/g, "")) * factor,
        step: 10 ** -decimals * factor,
        scale,
        percent: Boolean(percent),
        unit: unit?.[2] ?? "",
        start,
        end: i,
      });
      continue;
    }
    const previous = tokens[tokens.length - 1];
    if (/^[xX]\s*\d/.test(rest) && previous?.kind === "num" && line.slice(previous.start, i) !== "0") {
      tokens.push({ kind: "op", text: "*", start, end: (i += 1) });
    } else if (OPERATORS[ch]) {
      tokens.push({ kind: "op", text: OPERATORS[ch], start, end: (i += 1) });
    } else if (ch === "(" || ch === "（") {
      tokens.push({ kind: "open", text: "(", start, end: (i += 1) });
    } else if (ch === ")" || ch === "）") {
      tokens.push({ kind: "close", text: ")", start, end: (i += 1) });
    } else if (/[=＝≈≒]/.test(ch)) {
      tokens.push({ kind: "eq", text: ch, start, end: (i += 1) });
    } else {
      const word = /^[A-Za-z_\\][A-Za-z0-9_]*/.exec(rest)?.[0] ?? String.fromCodePoint(rest.codePointAt(0)!);
      i += word.length;
      tokens.push({ kind: "other", text: word, start, end: i });
    }
  }
  return tokens;
}

/** Recursive-descent evaluation of + - * / and parentheses. `null` when it is not well formed. */
function evaluate(tokens: Token[]): number | null {
  let at = 0;
  const op = (...wanted: string[]): string | null => {
    const token = tokens[at];
    if (token?.kind !== "op" || !wanted.includes(token.text)) return null;
    at += 1;
    return token.text;
  };
  const factor = (): number => {
    if (op("-")) return -factor();
    const token = tokens[at];
    at += 1;
    if (token?.kind === "num") return token.value;
    if (token?.kind !== "open") return NaN;
    const inner = sum();
    if (tokens[at]?.kind !== "close") return NaN;
    at += 1;
    return inner;
  };
  const product = (): number => {
    let value = factor();
    for (let sign = op("*", "/"); sign; sign = op("*", "/")) {
      value = sign === "*" ? value * factor() : value / factor();
    }
    return value;
  };
  const sum = (): number => {
    let value = product();
    for (let sign = op("+", "-"); sign; sign = op("+", "-")) {
      const term = product();
      const total = sign === "+" ? value + term : value - term;
      // "0.3 - 0.1 - 0.2" is 0, not the -2.8e-17 that floating point leaves
      const noise = Math.max(Math.abs(value), Math.abs(term)) * 1e-12;
      value = Math.abs(total) <= noise ? 0 : total;
    }
    return value;
  };
  const value = sum();
  return at === tokens.length && Number.isFinite(value) ? value : null;
}

/** The tokens of the formula that ends just before `end`, or `null` if its start is unclear. */
function formulaBefore(tokens: Token[], end: number, continuesLine: boolean): Token[] | null {
  let start = end;
  while (start > 0 && tokens[start - 1].kind !== "other" && tokens[start - 1].kind !== "eq") {
    start -= 1;
  }
  const before = tokens[start - 1];
  let formula = tokens.slice(start, end);
  // "（3 + 4 = 7）": the opening bracket belongs to the sentence
  let depth = 0;
  for (const token of formula) depth += token.kind === "open" ? 1 : token.kind === "close" ? -1 : 0;
  while (depth > 0 && formula[0]?.kind === "open") {
    formula = formula.slice(1);
    depth -= 1;
  }
  const first = formula[0];
  if (!first || depth !== 0 || formula.length > MAX_EXPRESSION_TOKENS) return null;
  if (!before && continuesLine) return null;
  if (first.kind === "op" && !(first.text === "-" && (!before || /^[=＝:：]$/.test(textOf(before))))) {
    return null;
  }
  if (before?.kind === "other") {
    // Only between numbers: "・3 + 4" is a bullet
    const joined = tokens[start - 2]?.kind;
    if (JOINS_NUMBERS.test(before.text) && (joined === "num" || joined === "close")) return null;
    // "価格8×0.5＋品質6×0.3 = 5.8": a label inside a longer formula, so this is only its tail
    let label = start - 1;
    while (tokens[label]?.kind === "other" && !/^[。．;；]$/.test(textOf(tokens[label]))) label -= 1;
    if (tokens[label]?.kind === "op") return null;
    if (/^[\^√!²³]$/.test(before.text)) return null;
    // "x2", "v1.2", "9:30", "f(3+4)"
    if (before.end === first.start && /^(?:[A-Za-z_\\].*|[.,:/_}\]])$/.test(before.text)) {
      const colonAfterText =
        before.text === ":" && tokens[start - 2]?.kind !== "num";
      if (!colonAfterText) return null;
    }
  }
  const numbers = formula.filter((t) => t.kind === "num").length;
  return numbers >= 2 && formula.some((t) => t.kind === "op") ? formula : null;
}

function textOf(token: Token): string {
  return token.kind === "num" ? "" : token.text;
}

function agrees(actual: number, stated: number, step: number, approximate: boolean): boolean {
  const rounding = Math.abs(actual) * 1e-9 + 1e-12;
  const difference = Math.abs(actual - stated);
  if (difference <= rounding) return true;
  // A result with more digits than were written may be rounded or cut: one step either way
  const onStep = Math.abs(actual / step - Math.round(actual / step)) * step <= rounding;
  return (approximate || !onStep) && difference < step + rounding;
}

function checkLine(line: string, continuesLine: boolean): ArithmeticMismatch[] {
  const tokens = tokenize(line);
  const found: ArithmeticMismatch[] = [];
  tokens.forEach((eq, index) => {
    if (eq.kind !== "eq") return;
    const formula = formulaBefore(tokens, index, continuesLine);
    if (!formula) return;

    let at = index + 1;
    let approximate = /[≈≒]/.test(eq.text);
    if (textOf(tokens[at] ?? eq) === "約") {
      approximate = true;
      at += 1;
    }
    const minus = tokens[at]?.kind === "op" && textOf(tokens[at]) === "-";
    const result = tokens[minus ? at + 1 : at];
    if (result?.kind !== "num") return;
    const after = tokens[(minus ? at + 1 : at) + 1];
    if (after) {
      // "= 2.8 + 3.15" is a step, not the result
      if (after.kind === "op" || after.kind === "num") return;
      if (after.kind === "other") {
        // "= 4〜6", "= 7 ± 1": the result is a range
        if (JOINS_NUMBERS.test(after.text)) return;
        if (/^[\^!²³]$/.test(after.text)) return;
        if (/^(?:余|あ|remainder|R\d*|r\d*|[kKMBT]|bn|thousand|million|billion|trillion)$/.test(after.text)) {
          return;
        }
        if (after.end - after.start > 0 && after.start === result.end) {
          if (/^[eE]\d/.test(after.text)) return;
          const next = tokens[tokens.indexOf(after) + 1];
          if (/^[.:,/]$/.test(after.text) && next?.kind === "num" && next.start === after.end) return;
        }
      }
    }

    const numbers = formula.filter((t) => t.kind === "num");
    const convertible = new Set(
      [...numbers, result].map((t) => t.unit).filter((u) => CONVERTIBLE_UNIT.test(u)),
    );
    if (convertible.size > 1) return;

    const actual = evaluate(formula);
    if (actual === null) return;
    const stated = minus ? -result.value : result.value;
    let step = result.step;
    if (approximate) {
      // "≈ 120,000" is rounded to its last non-zero digit
      while (step < Math.abs(stated) && Math.abs(stated / (step * 10) - Math.round(stated / (step * 10))) < 1e-9) {
        step *= 10;
      }
    }
    // The answer may leave out a unit on one side: "240*0.7 = 168万円", "218/485 = 44.9"
    const factors = [1];
    if (result.scale > 1) factors.push(result.scale);
    for (const t of numbers) if (t.scale > 1) factors.push(1 / t.scale);
    const anyPercent = numbers.some((t) => t.percent);
    const allPercent = numbers.every((t) => t.percent);
    if (result.percent) {
      // "218/485*100 = 44.9%", "100 - 15 = 85%": the formula is already in percent
      if (!allPercent) factors.push(0.01);
    } else if (anyPercent || formula.some((t) => t.kind === "op" && t.text === "/")) {
      factors.push(100);
    }
    if (factors.some((f) => agrees(actual * f, stated, step, approximate))) return;
    // "100 + 10% = 110" means 10% of 100, but "10% + 20% = 35%" has only one reading
    if (anyPercent && !(allPercent && result.percent) && formula.some((t) => t.kind === "op" && /[+-]/.test(t.text))) return;

    // "218/485 = 43.8%" and "218/485*100 = 43.8%" both mean 44.9%
    const shown =
      result.percent &&
      (allPercent || Math.abs(actual - stated) < Math.abs(actual - stated * 100))
        ? actual * 100
        : actual;
    found.push({
      expression: line.slice(formula[0].start, formula[formula.length - 1].end).trim(),
      stated: line.slice(minus ? tokens[at].start : result.start, result.end).trim(),
      actual: Number(shown.toPrecision(12)),
      percent: result.percent,
    });
  });
  return found;
}

export function findArithmeticMismatches(text: string): ArithmeticMismatch[] {
  if (!/[=＝≈≒]|\\approx/.test(text)) return [];
  const found = new Map<string, ArithmeticMismatch>();
  let continuesLine = false;
  for (const line of readableLines(text)) {
    for (const item of checkLine(line, continuesLine)) {
      const key = `${item.expression}=${item.stated}`;
      if (!found.has(key)) found.set(key, item);
    }
    if (line.trim()) continuesLine = /[+＋\-−–*×/÷^]\s*$/.test(line);
  }
  return [...found.values()];
}

/** Digits for display: grouped, with four decimals, or more where the numbers need them. */
export function formatCheckedResult({ actual, percent, stated }: ArithmeticMismatch): string {
  const statedDecimals = /\.(\d+)/.exec(stated)?.[1].length ?? 0;
  const smallDecimals = actual === 0 ? 0 : 3 - Math.floor(Math.log10(Math.abs(actual)));
  const digits = actual.toLocaleString("en-US", {
    maximumFractionDigits: Math.min(20, Math.max(4, statedDecimals, smallDecimals)),
  });
  return percent ? `${digits}%` : digits;
}
