import { createContext, use } from "react";

import { fetchedLater } from "./later";
import type { BlockSources, ReadBlock } from "./sources";

/** The text whose headings are listed, and the way to one of them. */
export interface Contents {
  blocks: readonly ReadBlock[];
  sources: BlockSources;
  /** Leads to the block with this number, and draws and unfolds first whatever that takes. */
  lead: (index: number) => void;
}

/** What every list of headings in a text lists. Nothing where only a part of a text is shown, as where two versions are compared. */
export const WithContents = createContext<Contents | null>(null);

const useList = fetchedLater(() => import("./contents-list"));

/** How high a line of the list is (`contents.css`), in `rem`: as many of them keep their place while the list is on its way. */
const LINE = 1.75;

/** The block that lists the headings of its page. What lists them is a file of its own. Without it the block says what it is. */
export function ContentsLeaf() {
  const contents = use(WithContents);
  const list = useList(contents !== null);
  if (contents !== null && typeof list === "object") return <list.ContentsList {...contents} />;
  const headings = contents?.blocks.filter(({ content }) => content.type === "heading") ?? [];
  const room = list === "coming" ? headings.length * LINE : 0;
  return <p style={{ minBlockSize: `${room}rem` }}>The headings of the page</p>;
}
