import { type InputRuleFinder, Mark, markInputRule } from "@tiptap/core";
import type { ParseRule } from "@tiptap/pm/model";

/** What a mark without attributes is: how it is written and read in HTML, and how it is asked for. */
interface Simple {
  tag: string;
  /** The HTML of other programs that means it, besides its own tag. */
  others?: readonly ParseRule[];
  keys: readonly string[];
  /** What is typed around words to get it. */
  signs?: readonly InputRuleFinder[];
  excludes?: string;
}

/** `fontWeight`, `fontStyle`: some programs wrap all that they copy in a `<b>` that is not bold. */
const unless =
  (style: "fontWeight" | "fontStyle") =>
  (element: HTMLElement): null | false =>
    element.style[style] === "normal" ? false : null;

const underlining =
  (line: string) =>
  (style: string): null | false =>
    style.includes(line) ? null : false;

/** Words between two signs, at the beginning or behind a space, as `**bold**`. */
const between = (sign: string): RegExp => {
  const one = sign.charAt(0);
  const [edge, letter] = [sign.replaceAll("*", String.raw`\*`), `[^${one}]`];
  return new RegExp(
    String.raw`(?:^|\s)(${edge}(?!\s+${edge})(${letter}+)${edge}(?!\s+${edge}))$`,
    "u",
  );
};

/** The same of code, which can follow a letter and may hold spaces, and no third sign beside it. */
function betweenTicks(
  text: string,
): ReturnType<Extract<InputRuleFinder, (text: string) => unknown>> {
  const match = /`([^`]+)`$/u.exec(text);
  const [whole, words] = match ?? [];
  if (match === null || whole === undefined || words === undefined) return null;
  if (text.charAt(match.index - 1) === "`") return null;
  return { index: match.index, text: whole, replaceWith: words };
}

/** Tiptap's own marks can be written as Markdown and read from it, which happens on the server here. */
function simple(
  name: string,
  { tag, others = [], keys, signs = [], excludes }: Simple,
): Mark<unknown> {
  return Mark.create({
    name,
    ...(excludes !== undefined && { excludes }),
    ...(name === "code" && { code: true, exitable: true }),
    parseHTML: () => [{ tag }, ...others],
    renderHTML: ({ HTMLAttributes }) => [tag, HTMLAttributes, 0],
    addKeyboardShortcuts: () =>
      Object.fromEntries(
        keys.map((key) => [key, ({ editor }) => editor.commands.toggleMark(name)]),
      ),
    addInputRules() {
      return signs.map((find) => markInputRule({ find, type: this.type }));
    },
  });
}

/** For a style that says of a part of bold or slanted words that it is not. */
const clears = (name: string) => (mark: { type: { name: string } }) => mark.type.name === name;

export const simpleMarks = [
  simple("bold", {
    tag: "strong",
    others: [
      { tag: "b", getAttrs: unless("fontWeight") },
      { style: "font-weight=400", clearMark: clears("bold") },
      {
        style: "font-weight",
        getAttrs: (value) => (/^(?:bold(?:er)?|[5-9]\d{2,})$/u.test(value) ? null : false),
      },
    ],
    keys: ["Mod-b", "Mod-B"],
    signs: [between("**"), between("__")],
  }),
  simple("italic", {
    tag: "em",
    others: [
      { tag: "i", getAttrs: unless("fontStyle") },
      { style: "font-style=normal", clearMark: clears("italic") },
      { style: "font-style=italic" },
    ],
    keys: ["Mod-i", "Mod-I"],
    signs: [between("*"), between("_")],
  }),
  simple("underline", {
    tag: "u",
    others: [{ style: "text-decoration", consuming: false, getAttrs: underlining("underline") }],
    keys: ["Mod-u", "Mod-U"],
  }),
  simple("strike", {
    tag: "s",
    others: [
      { tag: "del" },
      { tag: "strike" },
      { style: "text-decoration", consuming: false, getAttrs: underlining("line-through") },
    ],
    keys: ["Mod-Shift-s"],
    signs: [between("~~")],
  }),
  /**
   * Code beside every other mark. Two people who format the same words, one as code and one as bold, would
   * otherwise make a page that breaks the schema, which stops it for everybody.
   */
  simple("code", { tag: "code", keys: ["Mod-e"], signs: [betweenTicks], excludes: "code" }),
];
