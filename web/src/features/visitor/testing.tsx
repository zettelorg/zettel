import { render } from "@testing-library/react";

import { parseText } from "@/api/boundary";
import type { PublicLinkSecret, PublicPage, PublicPageRef } from "@/api/types";
import { testId } from "@/test/ids";
import { whenTestEnds } from "@/test/rest";

import { VisitorApp } from "./app";

/** What the tests of a visitor's pages share: a link, the pages that it shows, and a browser at its address. */
export const S = "/api/shared/{secret}";

function aSecret(text: string): PublicLinkSecret {
  const secret = parseText("PublicLinkSecret", text);
  if (secret === null) throw new Error("that is no secret of a link");
  return secret;
}

export const secret = aSecret("ab".repeat(32));
export const plan = testId("PageId", 1);
export const costs = testId("PageId", 2);
export const photo = testId("FileId", 1);

export const ref = (page_id: PublicPageRef["page_id"], title: string): PublicPageRef => ({
  page_id,
  title,
  icon: null,
  kind: "page",
});

/** "Plan", the page that the link was made for, with the pages below it. */
export function shared(changes: Partial<PublicPage> = {}): PublicPage {
  return {
    page: ref(plan, "Plan"),
    path: [],
    shows: "page_and_below",
    blocks: [
      {
        indent: 0,
        content: {
          type: "paragraph",
          text: [{ type: "text", text: "We leave at nine", marks: [] }],
        },
      },
    ],
    linked: [],
    people: [],
    files: [],
    database: null,
    values: [],
    ...changes,
  };
}

/** "Costs", below "Plan". */
export const below = (): PublicPage =>
  shared({ page: ref(costs, "Costs"), path: [ref(plan, "Plan")] });

/** Opens the browser at an address, as somebody does who was sent it. */
export function open(pathname: string) {
  window.history.replaceState(null, "", pathname);
  whenTestEnds(() => {
    window.history.replaceState(null, "", "/");
  });
  return render(<VisitorApp />);
}
