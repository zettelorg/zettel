import type { JSONContent } from "@tiptap/core";

type Attrs = Record<string, unknown>;

let made = 0;

const text = (value: string, marks: JSONContent["marks"] = []): JSONContent => ({
  type: "text",
  text: value,
  marks,
});

function block(kind: string, content: string | JSONContent[], attrs: Attrs = {}): JSONContent {
  const inline = typeof content === "string" ? (content === "" ? [] : [text(content)]) : content;
  return { type: "textBlock", attrs: { id: `g${made++}`, kind, ...attrs }, content: inline };
}

const leaf = (type: string, attrs: Attrs = {}): JSONContent => ({
  type,
  attrs: { id: `g${made++}`, ...attrs },
});

const cell = (type: "tableHeader" | "tableCell", value: string): JSONContent => ({
  type,
  content: value === "" ? [] : [text(value)],
});

const row = (type: "tableHeader" | "tableCell", ...cells: string[]): JSONContent => ({
  type: "tableRow",
  content: cells.map((value) => cell(type, value)),
});

const RUST = `// Message type 4: save acknowledgement.
pub struct SaveAck {
    /// Updates from this connection that are now durable.
    pub acked: u32,
}

fn is_saved(sent: u32, ack: &SaveAck) -> bool {
    sent == ack.acked
}`;

/** Every kind of block once, with the words of the design's sample page. */
export const samplePage: JSONContent[] = [
  block("paragraph", [
    text("The editor shows "),
    text("Saved", [{ type: "bold" }]),
    text(
      " only after the server confirms that an update is durable. Until then the indicator reads ",
    ),
    text("Saving", [{ type: "italic" }]),
    text(". See "),
    text("the protocol", [{ type: "link", attrs: { href: "https://example.org/protocol" } }]),
    text(" and "),
    text("synced", [{ type: "code" }]),
    text("."),
  ]),
  block("heading", "Why not trust synced", { level: 2 }),
  block("bulleted", "The server replies with message type 4 after each commit."),
  block("bulleted", "The payload is the number of this connection's updates now stored.", {
    indent: 1,
  }),
  block("bulleted", "Counts never decrease within one connection.", { indent: 1 }),
  block("numbered", "Send the update."),
  block("numbered", "Wait for the count."),
  block("heading", "States", { level: 2 }),
  block("callout", [
    text("Never show Saved from a timer.", [{ type: "bold" }]),
    text(" If no acknowledgement arrives within five seconds, switch to Offline."),
  ]),
  block("paragraph", "Keep the edits in memory until it does.", { indent: 1 }),
  block("toggle", "What the indicator can say"),
  block("paragraph", "Saved, Saving, and Not saved yet.", { indent: 1 }),
  block("quote", "A count of acknowledged updates is the smallest signal that does."),
  block("heading", "Wire format", { level: 3 }),
  { type: "codeBlock", attrs: { id: "gcode", language: "rust" }, content: [text(RUST)] },
  leaf("divider"),
  leaf("contents"),
  block("heading", "Open tasks", { level: 2 }),
  block("todo", "Add message type 4 to the server", { checked: true }),
  block("todo", "Show Offline after five seconds without an acknowledgement"),
  {
    type: "table",
    attrs: { id: "gtable" },
    content: [
      row("tableHeader", "Code", "Meaning", "Browser"),
      row("tableCell", "1001", "The server is stopping", "Reconnect"),
      row("tableCell", "4400", "A frame that is not valid", "Stop"),
    ],
  },
  block("paragraph", "هذا سطر من اليمين إلى اليسار."),
  block("paragraph", ""),
];

/** A line that is one link, shown as a preview or as an embed. */
const shownLink = (kind: "link_preview" | "embed", href: string): JSONContent =>
  block(kind, [text(href, [{ type: "link", attrs: { href } }])]);

const preview = (word: string): JSONContent[] => [
  block("heading", word, { level: 3 }),
  shownLink("link_preview", `https://example.org/${word}`),
];

/** Every state of a link that is shown as something else. `demoLinks` knows them by their last word. */
export const linksPage: JSONContent[] = [
  block("heading", "Link previews", { level: 2 }),
  ...[
    "trip",
    "plain",
    "bare",
    "waiting",
    "asking",
    "failed",
    "stale",
    "refused",
    "never-asked",
  ].flatMap(preview),
  block("heading", "Embeds", { level: 2 }),
  shownLink("embed", "https://vimeo.com/76979871"),
  shownLink("embed", "https://www.youtube.com/watch?v=aqz-KE-bpKQ"),
  shownLink("embed", "https://www.openstreetmap.org/#map=15/52.3702/4.8952"),
  shownLink("embed", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
  shownLink("embed", "https://example.org/no-site-of-ours"),
  block("paragraph", "A line of text below."),
];

const KINDS = ["paragraph", "paragraph", "bulleted", "todo", "paragraph", "heading"] as const;

/** A page as long as a book chapter, for measuring a key press. */
export const longPage = (blocks: number): JSONContent[] =>
  Array.from({ length: blocks }, (_, index) => {
    const kind = KINDS[index % KINDS.length] ?? "paragraph";
    const words = `Block ${index} of a long page, with enough words to fill a line or two of it.`;
    return block(kind, words, kind === "heading" ? { level: 2 } : {});
  });
