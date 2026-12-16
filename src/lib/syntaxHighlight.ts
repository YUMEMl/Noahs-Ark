/**
 * 依存なしの軽量シンタックスハイライター。HTML 文字列ではなくトークン配列を返すので、
 * 描画側は React のテキストとして出力でき、innerHTML を使わずに済む。
 * 各トークンは MessageBubble で `syn-<kind>` クラスになり、index.css の同名ルールで色が付く。
 */

export type SyntaxTokenKind =
  | "plain"
  | "kw"
  | "str"
  | "num"
  | "com"
  | "fn"
  | "type"
  | "op";

export interface SyntaxToken {
  kind: SyntaxTokenKind;
  text: string;
}

const COMMON_KEYWORDS = new Set([
  "if",
  "else",
  "elif",
  "for",
  "while",
  "loop",
  "match",
  "switch",
  "case",
  "default",
  "break",
  "continue",
  "return",
  "yield",
  "await",
  "async",
  "fn",
  "func",
  "function",
  "def",
  "class",
  "struct",
  "enum",
  "trait",
  "impl",
  "interface",
  "type",
  "const",
  "let",
  "var",
  "mut",
  "pub",
  "use",
  "mod",
  "import",
  "export",
  "from",
  "as",
  "in",
  "of",
  "where",
  "try",
  "catch",
  "finally",
  "throw",
  "raise",
  "new",
  "delete",
  "typeof",
  "instanceof",
  "true",
  "false",
  "null",
  "nil",
  "none",
  "None",
  "True",
  "False",
  "self",
  "Self",
  "this",
  "super",
  "static",
  "extern",
  "unsafe",
  "ref",
  "move",
  "dyn",
  "void",
  "int",
  "float",
  "double",
  "char",
  "bool",
  "auto",
  "template",
  "typename",
  "namespace",
  "using",
  "virtual",
  "override",
  "constexpr",
  "select",
  "SELECT",
  "FROM",
  "WHERE",
  "INSERT",
  "UPDATE",
  "DELETE",
  "CREATE",
  "TABLE",
  "JOIN",
  "LEFT",
  "RIGHT",
  "INNER",
  "ORDER",
  "GROUP",
  "BY",
  "LIMIT",
  "VALUES",
  "SET",
  "AND",
  "OR",
  "NOT",
  "NULL",
  "AS",
  "ON",
]);

const BUILTIN_TYPES = new Set([
  "String",
  "Vec",
  "Option",
  "Result",
  "HashMap",
  "HashSet",
  "Path",
  "PathBuf",
  "Arc",
  "Mutex",
  "Box",
  "Promise",
  "Record",
  "Array",
  "Map",
  "Set",
  "Date",
  "Error",
  "RegExp",
  "number",
  "string",
  "boolean",
  "unknown",
  "never",
  "any",
  "usize",
  "isize",
  "u8",
  "u16",
  "u32",
  "u64",
  "i8",
  "i16",
  "i32",
  "i64",
  "f32",
  "f64",
  "str",
  "dict",
  "list",
  "tuple",
  "bytes",
]);

const HASH_COMMENT_LANGS = new Set([
  "py",
  "python",
  "sh",
  "bash",
  "zsh",
  "shell",
  "ps1",
  "powershell",
  "pwsh",
  "yaml",
  "yml",
  "toml",
  "dockerfile",
  "makefile",
  "rb",
  "ruby",
  "r",
]);

const SQL_LANGS = new Set(["sql", "sqlite", "postgres", "mysql"]);

/** 1 行のコード文字列を安全なトークン列に分解する（最大長超過時はプレーン返却で O(n) 保証） */
export function tokenizeCodeLine(line: string, language: string): SyntaxToken[] {
  if (!line || line.length > 4000) {
    return [{ kind: "plain", text: line }];
  }

  const lang = language.toLowerCase().trim();
  const usesHashComment = HASH_COMMENT_LANGS.has(lang);
  const usesSqlComment = SQL_LANGS.has(lang);
  const tokens: SyntaxToken[] = [];
  let i = 0;
  const n = line.length;

  const push = (kind: SyntaxTokenKind, text: string) => {
    if (!text) return;
    const prev = tokens[tokens.length - 1];
    if (prev && prev.kind === kind) {
      prev.text += text;
    } else {
      tokens.push({ kind, text });
    }
  };

  while (i < n) {
    const ch = line[i];
    const next = i + 1 < n ? line[i + 1] : "";

    // 行コメント: // or # or --
    if (
      (ch === "/" && next === "/") ||
      (usesHashComment && ch === "#") ||
      (usesSqlComment && ch === "-" && next === "-")
    ) {
      push("com", line.slice(i));
      break;
    }

    // インラインブロックコメント /* ... */
    if (ch === "/" && next === "*") {
      const end = line.indexOf("*/", i + 2);
      if (end >= 0) {
        push("com", line.slice(i, end + 2));
        i = end + 2;
      } else {
        push("com", line.slice(i));
        break;
      }
      continue;
    }

    // 文字列リテラル ("...", '...', `...`)
    if (ch === '"' || ch === "'" || ch === "`") {
      const quote = ch;
      let j = i + 1;
      while (j < n) {
        if (line[j] === "\\" && j + 1 < n) {
          j += 2;
          continue;
        }
        if (line[j] === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      push("str", line.slice(i, j));
      i = j;
      continue;
    }

    // 数値リテラル
    if (
      (ch >= "0" && ch <= "9") &&
      (i === 0 || !/[A-Za-z0-9_$]/.test(line[i - 1]))
    ) {
      let j = i + 1;
      while (j < n && /[0-9a-fA-FxXoObB._]/.test(line[j])) {
        j += 1;
      }
      push("num", line.slice(i, j));
      i = j;
      continue;
    }

    // HTML/XML タグ名
    if ((lang === "html" || lang === "htm" || lang === "xml" || lang === "svg" || lang === "tsx" || lang === "jsx") && ch === "<") {
      const m = line.slice(i).match(/^<\/?[A-Za-z][A-Za-z0-9_-]*/);
      if (m) {
        push("kw", m[0]);
        i += m[0].length;
        continue;
      }
    }

    // 識別子・キーワード・型・関数呼び出し
    if (/[A-Za-z_$]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_$-]/.test(line[j])) {
        // `-` は CSS / PowerShell コマンド名のみ識別子扱い
        if (line[j] === "-" && !["css", "ps1", "powershell", "pwsh"].includes(lang)) {
          break;
        }
        j += 1;
      }
      const word = line.slice(i, j);
      const after = j < n ? line[j] : "";
      if (COMMON_KEYWORDS.has(word)) {
        push("kw", word);
      } else if (BUILTIN_TYPES.has(word) || (/^[A-Z][A-Za-z0-9_]*$/.test(word) && word.length > 1)) {
        push("type", word);
      } else if (after === "(" || after === "!") {
        push("fn", word);
      } else {
        push("plain", word);
      }
      i = j;
      continue;
    }

    // 演算子・記号
    if ("=+-*/%&|^!<>?:".includes(ch)) {
      push("op", ch);
      i += 1;
      continue;
    }

    push("plain", ch);
    i += 1;
  }

  return tokens;
}
