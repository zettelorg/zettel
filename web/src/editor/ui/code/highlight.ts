import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type EditorState, Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { AttrStep } from "@tiptap/pm/transform";
import { Decoration, type DecorationAttrs, DecorationSet } from "@tiptap/pm/view";

import { languageOf } from "./languages";
import type { Token, TokenKind, Tokenize } from "./tokens";

import "./code.css";

/** Longer code than this is shown plain: reading it again at every key would be felt. */
export const LONGEST_HIGHLIGHTED = 20_000;

interface Highlighted {
  decorations: DecorationSet;
  /** Whether the page has had code that a grammar can read, which is when the grammars are fetched. */
  wanted: boolean;
}

const key = new PluginKey<Highlighted>("codeHighlight");

/** Tells the plugin that the grammars have arrived. */
const LOADED = "loaded";

const classes = new Map<TokenKind, DecorationAttrs>();

/** One object per kind: a page can have thousands of pieces. */
function classOf(kind: TokenKind): DecorationAttrs {
  const known = classes.get(kind);
  if (known) return known;
  const made = { class: `tok-${kind}` };
  classes.set(kind, made);
  return made;
}

interface CodeBlock {
  node: Node;
  /** Where its text begins. */
  start: number;
}

const isCode = (node: Node): boolean => node.type.name === "codeBlock";

const isReadable = (node: Node): boolean =>
  languageOf(node.attrs["language"]) !== null && node.content.size <= LONGEST_HIGHLIGHTED;

/** The code blocks of the page that reach into the stretch. They are never inside another block. */
function codeBlocksIn(doc: Node, from: number, to: number): CodeBlock[] {
  const blocks: CodeBlock[] = [];
  doc.nodesBetween(Math.max(from, 0), Math.min(to, doc.content.size), (node, pos) => {
    if (isCode(node)) blocks.push({ node, start: pos + 1 });
    return false;
  });
  return blocks;
}

/**
 * The stretch of the new page that a change wrote, or `null` for none. A change of an attribute
 * moves nothing, and still makes its block another one.
 */
function changedStretch(tr: Transaction): [number, number] | null {
  let from = Infinity;
  let to = -Infinity;
  const widen = (index: number, start: number, end: number) => {
    const later = tr.mapping.slice(index + 1);
    from = Math.min(from, later.map(start, -1));
    to = Math.max(to, later.map(end, 1));
  };
  tr.steps.forEach((step, index) => {
    if (step instanceof AttrStep) widen(index, step.pos, step.pos + 1);
    step.getMap().forEach((_oldStart, _oldEnd, start, end) => widen(index, start, end));
  });
  return from <= to ? [from, to] : null;
}

/** Reads code, and remembers what it read: a block that nobody changed is the same node as before. */
class Reader {
  tokenize: Tokenize | null = null;
  private readonly read = new WeakMap<Node, readonly Token[]>();

  tokensOf(node: Node): readonly Token[] {
    const language = languageOf(node.attrs["language"]);
    if (!this.tokenize || !language || node.content.size > LONGEST_HIGHLIGHTED) return [];
    const known = this.read.get(node);
    if (known) return known;
    const tokens = this.tokenize(language.grammar, node.textContent);
    this.read.set(node, tokens);
    return tokens;
  }

  decorate({ node, start }: CodeBlock): Decoration[] {
    return this.tokensOf(node).map(({ from, to, kind }) =>
      Decoration.inline(start + from, start + to, classOf(kind)),
    );
  }
}

function build(reader: Reader, { doc }: EditorState): Highlighted {
  const blocks = codeBlocksIn(doc, 0, doc.content.size);
  const decorations = DecorationSet.create(
    doc,
    blocks.flatMap((block) => reader.decorate(block)),
  );
  return { decorations, wanted: blocks.some(({ node }) => isReadable(node)) };
}

/**
 * After a change: the pieces of the blocks it did not touch move with their text, and only the code
 * blocks it wrote are read again. A key in a paragraph reads nothing.
 */
function follow(reader: Reader, value: Highlighted, tr: Transaction): Highlighted {
  const stretch = changedStretch(tr);
  const blocks = stretch ? codeBlocksIn(tr.doc, ...stretch) : [];
  let decorations = value.decorations.map(tr.mapping, tr.doc);
  for (const block of blocks) {
    const end = block.start + block.node.content.size;
    decorations = decorations
      .remove(decorations.find(block.start, end))
      .add(tr.doc, reader.decorate(block));
  }
  const wanted = value.wanted || blocks.some(({ node }) => isReadable(node));
  const isSame = decorations === value.decorations && wanted === value.wanted;
  return isSame ? value : { decorations, wanted };
}

export interface CodeHighlightOptions {
  /** Fetches the grammars. They are a file of their own, which a page without code never asks for. */
  load: () => Promise<Tokenize>;
}

/**
 * Draws the pieces of code in colours, by the language its block names. Nothing is stored: the
 * colours are decorations, and each reader's browser works them out.
 */
export const CodeHighlight = Extension.create<CodeHighlightOptions>({
  name: "codeHighlight",
  addOptions: () => ({ load: async () => (await import("./tokenizer")).tokenize }),
  addProseMirrorPlugins() {
    const { editor } = this;
    const { load } = this.options;
    const reader = new Reader();
    let isAsked = false;
    const fetchOnce = (state: EditorState) => {
      if (isAsked || key.getState(state)?.wanted !== true) return;
      isAsked = true;
      const arrived = (tokenize: Tokenize) => {
        reader.tokenize = tokenize;
        if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(key, LOADED));
      };
      // Without the grammars, as when the connection is gone, code stays plain and whole.
      load().then(arrived, () => undefined);
    };
    return [
      new Plugin<Highlighted>({
        key,
        state: {
          init: (_, state) => build(reader, state),
          apply: (tr, value, _before, state) => {
            if (tr.getMeta(key) === LOADED) return build(reader, state);
            return tr.docChanged ? follow(reader, value, tr) : value;
          },
        },
        view: (view) => {
          fetchOnce(view.state);
          return { update: ({ state }) => fetchOnce(state) };
        },
        props: { decorations: (state) => key.getState(state)?.decorations },
      }),
    ];
  },
});
