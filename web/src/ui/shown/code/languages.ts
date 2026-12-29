/** A language that code can be shown in. */
export interface Language {
  /** What the block stores, and what stands behind a Markdown fence: `rust`, `c++`. */
  name: string;
  /** What a person reads in the list. */
  label: string;
  /** The grammar that reads it. Several names can share one. */
  grammar: Grammar;
  /** Other names for it that pasted and imported code comes with. */
  aliases: readonly string[];
}

/** The grammars of the highlighter, by the names it knows them and their parts under. */
export const GRAMMARS = [
  "bash",
  "c",
  "cpp",
  "csharp",
  "css",
  "diff",
  "dockerfile",
  "go",
  "ini",
  "java",
  "javascript",
  "json",
  "kotlin",
  "lua",
  "markdown",
  "nix",
  "php",
  "python",
  "ruby",
  "rust",
  "sql",
  "swift",
  "typescript",
  "xml",
  "yaml",
] as const;

export type Grammar = (typeof GRAMMARS)[number];

type Row = [name: string, label: string, grammar: Grammar, aliases?: string];

const ROWS: readonly Row[] = [
  ["bash", "Shell", "bash", "sh shell zsh console"],
  ["c", "C", "c", "h"],
  ["c++", "C++", "cpp", "cpp cc cxx hpp"],
  ["c#", "C#", "csharp", "csharp cs"],
  ["css", "CSS", "css"],
  ["diff", "Diff", "diff", "patch"],
  ["dockerfile", "Dockerfile", "dockerfile", "docker"],
  ["go", "Go", "go", "golang"],
  ["html", "HTML", "xml", "xhtml svg"],
  ["java", "Java", "java"],
  ["javascript", "JavaScript", "javascript", "js jsx mjs cjs"],
  ["json", "JSON", "json", "jsonc json5"],
  ["kotlin", "Kotlin", "kotlin", "kt kts"],
  ["lua", "Lua", "lua"],
  ["markdown", "Markdown", "markdown", "md"],
  ["nix", "Nix", "nix"],
  ["php", "PHP", "php"],
  ["python", "Python", "python", "py"],
  ["ruby", "Ruby", "ruby", "rb"],
  ["rust", "Rust", "rust", "rs"],
  ["sql", "SQL", "sql", "postgres postgresql mysql sqlite"],
  ["swift", "Swift", "swift"],
  ["toml", "TOML", "ini", "ini"],
  ["typescript", "TypeScript", "typescript", "ts tsx mts cts"],
  ["xml", "XML", "xml"],
  ["yaml", "YAML", "yaml", "yml"],
];

/** Every language there is a grammar for, in the order of the list. */
export const LANGUAGES: readonly Language[] = ROWS.map(([name, label, grammar, aliases = ""]) => ({
  name,
  label,
  grammar,
  aliases: aliases === "" ? [] : aliases.split(" "),
}));

const BY_NAME = new Map<string, Language>(
  LANGUAGES.flatMap((language) =>
    [language.name, ...language.aliases].map((name): [string, Language] => [name, language]),
  ),
);

/**
 * The language a block says it is in, or `null` when it says none or one there is no grammar for.
 * Such code is shown as plain text, and keeps what it says.
 */
export const languageOf = (stored: unknown): Language | null =>
  typeof stored === "string" ? (BY_NAME.get(stored.trim().toLowerCase()) ?? null) : null;
