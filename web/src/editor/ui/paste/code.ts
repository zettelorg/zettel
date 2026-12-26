import { all, classesOf } from "./dom";

/** The names of Trilium's code notes are types of files. These are the ones a name is not found in. */
const OTHER_NAMES: Record<string, string> = {
  csrc: "c",
  "c++src": "cpp",
  csharp: "c#",
  sh: "bash",
  "plain text": "",
  plain: "",
  text: "",
  none: "",
};

/** "language-Rust", "language-text-x-python", "language-application-javascript-env-backend". */
function fromClass(name: string): string | null {
  const [, raw] = /^(?:language|lang|highlight-source|highlight-text)-(.+)$/u.exec(name) ?? [];
  if (raw === undefined) return null;
  const plain = raw.replace(/^(?:text|application)-(?:x-)?/u, "").replace(/-env-.*$/u, "");
  return OTHER_NAMES[plain] ?? plain;
}

/** The language a code block names: on itself, on the `<code>` in it, or on what GitHub wraps it in. */
function languageOf(pre: HTMLElement): string {
  const named = pre.getAttribute("data-language") ?? pre.getAttribute("lang");
  if (named !== null) return named.toLowerCase();
  const code = pre.querySelector("code");
  const wrapper = pre.closest("div.highlight");
  for (const element of [code, pre, wrapper]) {
    for (const name of element ? classesOf(element) : []) {
      const language = fromClass(name);
      if (language !== null) return language;
    }
  }
  return "";
}

/** Says the language of each code block where our own blocks say it, and keeps its lines. */
export function readCode(root: HTMLElement): void {
  for (const pre of all(root, "pre")) {
    const language = languageOf(pre).slice(0, 40);
    if (language === "") pre.removeAttribute("data-language");
    else pre.dataset["language"] = language;
    for (const br of all(pre, "br")) br.replaceWith("\n");
  }
}
