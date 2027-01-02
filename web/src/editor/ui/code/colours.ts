// This file is fetched after the editor, whose modules it uses. Naming the editor here says so to
// the bundler: without it, what both use is cut out of the editor's file into a third one.
import "../../editor";

import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";
import { AttrStep } from "@tiptap/pm/transform";
import { Decoration, type DecorationAttrs, DecorationSet } from "@tiptap/pm/view";

import { tokenClass } from "@/ui/shown/code/read";
import { tokenize as byGrammar } from "@/ui/shown/code/tokenizer";
import type { Token, TokenKind, Tokenize } from "@/ui/shown/code/tokens";

import { idOf } from "../../flat/model";
import type { Drawing } from "../drawnLater";
import { grammarOf } from "./highlight";
import { NearCode } from "./nearCode";

const classes = new Map<TokenKind, DecorationAttrs>();

/** One object per kind: a page can have thousands of pieces. */
function classOf(kind: TokenKind): DecorationAttrs {
  const known = classes.get(kind);
  if (known) return known;
  const made = { class: tokenClass(kind) };
  classes.set(kind, made);
  return made;
}

interface CodeBlock {
  node: Node;
  /** Where its text begins. */
  start: number;
}

const isCode = (node: Node): boolean => node.type.name === "codeBlock";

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
function reading(tokenize: Tokenize) {
  const read = new WeakMap<Node, readonly Token[]>();
  const tokensOf = (node: Node): readonly Token[] => {
    const grammar = grammarOf(node);
    if (grammar === null) return [];
    const known = read.get(node);
    if (known) return known;
    const tokens = tokenize(grammar, node.textContent);
    read.set(node, tokens);
    return tokens;
  };
  return ({ node, start }: CodeBlock): Decoration[] =>
    tokensOf(node).map(({ from, to, kind }) =>
      Decoration.inline(start + from, start + to, classOf(kind)),
    );
}

/** On a transaction that changes nothing: the id of a block whose colours are drawn from now on. */
const NEAR = "codeIsNear";

const codeIn = (doc: Node) => codeBlocksIn(doc, 0, doc.content.size);

/** The colours of one page. */
class Colours implements Drawing {
  private readonly editor: Editor;
  private readonly decorate: (block: CodeBlock) => Decoration[];
  /** The ids of the blocks that have been near the screen. They are this reader's, and no part of the page. */
  private readonly met = new Set<string>();
  private readonly near: NearCode;

  constructor(editor: Editor, tokenize: Tokenize) {
    this.editor = editor;
    this.decorate = reading(tokenize);
    this.near = new NearCode(editor.view, (node) => this.meet(node));
  }

  begin(): () => void {
    this.near.look();
    return () => this.near.stop();
  }

  draw({ doc }: EditorState, was?: { tr: Transaction; now: DecorationSet }): DecorationSet {
    if (!was) {
      const met = codeIn(doc).filter((block) => this.isMet(block));
      return DecorationSet.create(doc, met.flatMap(this.decorate));
    }
    if (was.tr.docChanged) return this.follow(was.tr, was.now);
    const id: unknown = was.tr.getMeta(NEAR);
    const block = id === undefined ? undefined : codeIn(doc).find(({ node }) => idOf(node) === id);
    return block ? was.now.add(doc, this.decorate(block)) : was.now;
  }

  private isMet({ node }: CodeBlock): boolean {
    return this.met.has(idOf(node) ?? "");
  }

  /** A block is near for the first time. Says whether it got colours for that. */
  private meet(node: Node): boolean {
    const id = idOf(node);
    if (id === null || this.met.has(id)) return false;
    this.met.add(id);
    // One that no grammar reads has no colours to wait for. If it is given a language, it gets them at once.
    if (grammarOf(node) === null) return false;
    this.editor.view.dispatch(this.editor.state.tr.setMeta(NEAR, id));
    return true;
  }

  private follow(tr: Transaction, now: DecorationSet): DecorationSet {
    const stretch = changedStretch(tr);
    let decorations = now.map(tr.mapping, tr.doc);
    for (const block of stretch ? codeBlocksIn(tr.doc, ...stretch) : []) {
      const end = block.start + block.node.content.size;
      decorations = decorations.remove(decorations.find(block.start, end));
      if (this.isMet(block)) decorations = decorations.add(tr.doc, this.decorate(block));
      else this.near.look();
    }
    return decorations;
  }
}

/**
 * Draws the pieces of code in colours, by the language its block names. Nothing is stored: the
 * colours are decorations, and each reader's browser works them out.
 *
 * **Only code that has been near the screen has colours**, and it gets them one block after the other, with a picture of
 * the page between two: a page can have hundreds of large blocks, which together would keep it for many seconds. Once
 * a block has its colours it keeps them, also through a change, in the same picture as that.
 *
 * After a change the pieces of the blocks it did not touch move with their text, and only the code
 * blocks it wrote are read again. A key in a paragraph reads nothing.
 */
export const codeColours = (editor: Editor, tokenize: Tokenize = byGrammar): Drawing =>
  new Colours(editor, tokenize);
