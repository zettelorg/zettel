import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { type Client, linesOf, pasteHtml, run, select } from "../fuzz/client";
import { freeEditors } from "../fuzz/free";
import { closeClients, closeClientsAfterEach, Pair } from "../fuzz/pair";
import { Rng } from "../fuzz/rng";
import { block, type SeedBlock } from "../fuzz/seed";
import { deleteBlocks, duplicateBlocks, moveBlock, moveDown, moveUp } from "./moving";
import { indent, outdent } from "./nesting";
import { readOutline } from "./outline";
import { closedToggles, flipToggle } from "./outlinePlugin";
import { joinBackward, splitBlock } from "./text";
import { type Target, turnInto } from "./turnInto";

closeClientsAfterEach();

/** Many more of them: `VITE_ROUNDS=3000`, and then others with `VITE_FROM=3000`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 60);
const first = Number(import.meta.env["VITE_FROM"] ?? 0);
const STEPS = 40;

const KINDS: readonly Target[] = [
  { kind: "heading", level: 1 },
  { kind: "heading", level: 2 },
  { kind: "heading", level: 3 },
  { kind: "toggle" },
  { kind: "paragraph" },
  { kind: "bulleted" },
  { kind: "numbered" },
];

/** Words of one character, which nobody can divide. */
const WORDS = /[\u4e00-\u9fff]/g;
const wordAt = (at: number): string => String.fromCharCode(0x4e00 + (at % 20_000));

/** Each word that is on a page once, with whether it is to be seen: by the elements, and not by what the plugin thinks. */
function wordsOf({ editor }: Client): Map<string, boolean> {
  const words = new Map<string, boolean>();
  const copied = new Set<string>();
  for (const element of editor.view.dom.children) {
    for (const word of element.textContent.match(WORDS) ?? []) {
      if (words.has(word)) copied.add(word);
      words.set(word, !element.hasAttribute("hidden"));
    }
  }
  for (const word of copied) words.delete(word);
  return words;
}

/** The blocks that do not look as what stands around them says: hidden, with another number, or not. */
function wrongLooks({ editor }: Client): number[] {
  return readOutline(editor.state.doc, closedToggles(editor.state)).flatMap((item, index) => {
    const element = editor.view.dom.children[index];
    const number = element?.getAttribute("data-number") ?? null;
    const isHidden = element?.hasAttribute("hidden") === true;
    const isRight =
      isHidden === (item.hiddenBy !== null) &&
      number === (item.number === null ? null : String(item.number));
    return isRight ? [] : [index];
  });
}

/** Watches every change of somebody's page: none hides a word that was to be seen, but one that folds something. */
class Watch {
  folds = false;
  readonly broken: string[] = [];

  constructor(client: Client, doing: () => string) {
    let was = wordsOf(client);
    client.editor.on("transaction", () => {
      const now = wordsOf(client);
      const gone = [...now].filter(([word, isShown]) => !isShown && was.get(word) === true);
      if (gone.length > 0 && !this.folds) {
        this.broken.push(`${doing()} hides ${gone.map(([word]) => word).join("")}`);
      }
      was = now;
      const wrong = wrongLooks(client);
      if (wrong.length > 0) this.broken.push(`${doing()} leaves ${wrong.join()} as it was`);
    });
  }
}

let typed = 0;
const word = () => wordAt(100 + typed++);

/** One thing that somebody does. Those that do not apply do nothing. */
type Deed = (client: Client, rng: Rng) => void;

const somewhere: Deed = (client, rng) => {
  const lines = linesOf(client.editor.state.doc);
  // All can be deleted that has text.
  if (lines.length === 0) return;
  const line = rng.int(lines.length);
  select(client, line, rng.int((lines[line]?.size ?? 0) + 1));
};
const over: Deed = (client, rng) => {
  const { state, view } = client.editor;
  const [from, to] = [rng.int(state.doc.content.size), rng.int(state.doc.content.size)];
  const [$from, $to] = [state.doc.resolve(from), state.doc.resolve(to)];
  view.dispatch(state.tr.setSelection(TextSelection.between($from, $to)));
};

const DEEDS: Record<string, Deed> = {
  "moves up": (client) => void run(client, moveUp),
  "moves down": (client) => void run(client, moveDown),
  drags: (client, rng) => {
    const count = client.editor.state.doc.childCount;
    const place = { before: rng.int(count + 1), indent: rng.int(3) };
    run(client, moveBlock(rng.int(count), place));
  },
  deletes: (client) => void run(client, deleteBlocks),
  "deletes text": (client) => void client.editor.commands.deleteSelection(),
  duplicates: (client) => void run(client, duplicateBlocks),
  "presses Enter": (client) => void run(client, splitBlock),
  joins: (client) => void run(client, joinBackward),
  indents: (client) => void run(client, indent),
  outdents: (client) => void run(client, outdent),
  "turns into": (client, rng) => void run(client, turnInto(rng.pick(KINDS))),
  types: (client) => void client.editor.commands.insertContent(` ${word()} `),
  pastes: (client, rng) =>
    pasteHtml(client, `<h${1 + rng.int(3)}>${word()}</h1><p>${word()}</p><p>${word()}</p>`),
  undoes: (client) => void client.editor.commands.undo(),
  redoes: (client) => void client.editor.commands.redo(),
};

function pageOf(rng: Rng): SeedBlock[] {
  let depth = 0;
  return Array.from({ length: 10 }, (_, at) => {
    depth = rng.int(Math.min(depth + 1, 2) + 1);
    return block(`b${at}`, wordAt(at), depth);
  });
}

interface Person {
  client: Client;
  watch: Watch;
}

/** One step of somebody. Answers with what it was. */
function step({ client, watch }: Person, rng: Rng, say: (doing: string) => void): string {
  if (rng.chance(0.3)) {
    say("folds");
    watch.folds = true;
    run(client, flipToggle(rng.int(client.editor.state.doc.childCount)));
    watch.folds = false;
    return "folds";
  }
  if (rng.chance(0.6)) (rng.chance(0.8) ? somewhere : over)(client, rng);
  const [name, deed] = rng.pick(Object.entries(DEEDS));
  say(name);
  deed(client, rng);
  return name;
}

function play(seed: number): string[] {
  const rng = new Rng(seed);
  const pair = new Pair(pageOf(rng));
  let doing = "";
  const say = (what: string) => {
    doing = what;
  };
  const people = [pair.a, pair.b].map((client) => ({
    client,
    watch: new Watch(client, () => doing),
  }));
  const log: string[] = [];
  const broken = () => people.flatMap(({ watch }) => watch.broken);
  for (let at = 0; at < 6; at += 1) {
    select(pair.a, at, 0);
    run(pair.a, turnInto(rng.pick(KINDS)));
  }
  while (log.length < STEPS && broken().length === 0) {
    log.push(step(rng.pick(people), rng, say));
    if (rng.chance(0.4)) {
      say(`what somebody else did (${log.slice(-4).join()})`);
      pair.sync({ asBatch: rng.chance(0.3), asOne: rng.chance(0.3) });
    }
  }
  const found = broken();
  closeClients();
  return found.length === 0 ? [] : [`${found[0] ?? ""} after ${log.join(", ")}`];
}

describe("folding, whatever people do on a page", () => {
  it("is only what somebody folds: nothing else hides a word that was to be seen", async () => {
    for (let seed = first; seed < first + rounds; seed += 1) {
      expect(play(seed), `seed ${seed}`).toEqual([]);
      await freeEditors();
    }
  });

  // What is folded would otherwise open for everything, and that holds the other test as well.
  it("stays while something else on the page changes", () => {
    const pair = new Pair(["A", "a", "B", "b"].map((text) => block(text, text)));
    for (const index of [0, 2]) {
      select(pair.a, index, 0);
      run(pair.a, turnInto({ kind: "heading", level: 1 }));
    }
    run(pair.a, flipToggle(0));
    select(pair.a, 3, 1);
    run(pair.a, splitBlock);
    run(pair.a, duplicateBlocks);
    pair.sync();
    select(pair.b, 1, 1);
    run(pair.b, splitBlock);
    pair.sync();
    expect([...closedToggles(pair.a.editor.state)]).toEqual(["A"]);
  });
});
