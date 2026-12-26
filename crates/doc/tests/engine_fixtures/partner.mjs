// Real Yjs and y-tiptap as the other side of a test in `../engine_tests/yjs.rs`, which starts it.
//
// It reads one command a line and answers each with one line. Bytes are in hexadecimal.
import { createInterface } from "node:readline";
import * as Y from "yjs";
import { Client, canonical, treeOf } from "./client.mjs";
import { random, randomEdit } from "./edits.mjs";
import { schema } from "./schema.mjs";

const bytes = (hex) => new Uint8Array(Buffer.from(hex, "hex"));
const hex = (data) => Buffer.from(data).toString("hex");

let client;
let choices;

const commands = {
  /** A new editor. */
  open: (id, seed) => {
    client = new Client(Number(id));
    choices = random(Number(seed));
    return "";
  },
  /** One random edit. The answer is the updates it made. */
  edit: () => {
    client.edit((tr) => randomEdit(choices, tr));
    return client.take().map(hex).join(" ");
  },
  /** Types into the text that has `needle` in it, at an offset. The answer is as above. */
  type: (needle, offset, text) => {
    client.edit((tr) => {
      const found = [];
      tr.doc.descendants((node, at) => {
        const start = node.isTextblock ? node.textContent.indexOf(needle) : -1;
        if (start >= 0) found.push(at + 1);
      });
      if (found.length !== 1) throw new Error(`${needle} is there ${found.length} times`);
      const at = found[0] + Number(offset);
      tr.insert(at, schema.text(text, tr.doc.resolve(at).marks()));
    });
    return client.take().map(hex).join(" ");
  },
  /** An update from the other side. The answer is what Yjs tidied up after it. */
  receive: (update) => {
    client.receive(bytes(update));
    return client.take().map(hex).join(" ");
  },
  tree: () => canonical(treeOf(client.root)),
  /** What an editor shows that opens a page with these bytes, and what it writes by itself. */
  opened: (snapshot) => {
    const other = new Client(3);
    other.receive(bytes(snapshot));
    other.edit(() => {});
    if (other.take().length > 0) throw new Error("the editor repaired the page");
    return canonical(treeOf(other.root));
  },
  state: () => hex(Y.encodeStateAsUpdate(client.doc)),
};

for await (const line of createInterface({ input: process.stdin })) {
  const [command, ...values] = line.split(" ");
  console.log(commands[command](...values));
}
