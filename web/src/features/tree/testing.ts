import { parseText, timestamp } from "@/api/boundary";
import type { PageNode, Position, Space, TreePage } from "@/api/types";
import { testId, testTime } from "@/test/ids";

import type { TreeSource } from "./load";
import type { TreeParent } from "./model";

/** A position for a test, as it comes in a response: `testPosition("a0")`. */
export function testPosition(text: string): Position {
  const position = parseText("Position", text);
  if (position === null) throw new Error(`"${text}" is no position`);
  return position;
}

/** Page `n` at the top of space 1, in the order of the numbers. */
export function aNode(n: number, changes: Partial<PageNode> = {}): PageNode {
  return {
    id: testId("PageId", n),
    space_id: testId("SpaceId", 1),
    placement: { at: "root" },
    position: testPosition(n.toString(36).padStart(6, "0")),
    title: `Page ${n}`,
    icon: null,
    level: "edit",
    updated_at: testTime("2026-12-01T09:00:00Z"),
    ...changes,
  };
}

/** Page `n` below page `parent`. */
export function aChild(n: number, parent: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { placement: { at: "child", parent_id: testId("PageId", parent) }, ...changes });
}

/** Page `n` below something the reader may not see. */
export function aDetached(n: number, changes: Partial<PageNode> = {}): PageNode {
  return aNode(n, { placement: { at: "detached" }, position: null, ...changes });
}

/** Team space `n`, in the order of the numbers. */
export function aSpace(n: number, changes: Partial<Space> = {}): Space {
  return {
    id: testId("SpaceId", n),
    kind: { kind: "team" },
    name: `Space ${n}`,
    icon: null,
    position: testPosition(n.toString(36).padStart(6, "0")),
    level: "edit",
    ...changes,
  };
}

export const inSpace = (n: number): TreeParent => ({ in: "space", space_id: testId("SpaceId", n) });
export const inPage = (n: number): TreeParent => ({ in: "page", page_id: testId("PageId", n) });
export const shared: TreeParent = { in: "shared" };

/** One part of the tree as the server sends it. */
export function aPart(pages: readonly PageNode[], next: PageNode | null = null): TreePage {
  return { pages: [...pages], next: next?.id ?? null };
}

/**
 * A workspace of `count` pages for tests of speed: `perParent` pages at the top of space 1, and
 * below each page as many again, level by level.
 */
export function manyNodes(count: number, perParent = 10): PageNode[] {
  const nodes: PageNode[] = [];
  const updated_at = timestamp(new Date("2026-12-01T09:00:00Z"));
  for (let n = 1; n <= count; n += 1) {
    const parent = Math.floor((n - 1) / perParent);
    nodes.push(parent === 0 ? aNode(n, { updated_at }) : aChild(n, parent, { updated_at }));
  }
  return nodes;
}

/** A question the code under test asked, for the test to answer when it likes. */
export interface Asked<Question, Answer> {
  question: Question;
  answer(value: Answer): Promise<void>;
  fail(error: Error): Promise<void>;
}

/** Lets what follows an answer happen before the test goes on. */
export async function settled(): Promise<void> {
  for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
}

function asking<Question, Answer>(asked: Asked<Question, Answer>[]) {
  return (question: Question) =>
    new Promise<Answer>((resolve, reject) => {
      asked.push({
        question,
        answer: (value) => {
          resolve(value);
          return settled();
        },
        fail: (error) => {
          reject(error);
          return settled();
        },
      });
    });
}

/**
 * A server whose answers the test gives by hand, in any order: `parts[0].answer(aPart([…]))`.
 * It answers a question about the spaces at once, with `spaces`, unless `holdSpaces` is set: then
 * those wait in `asked` like the others.
 */
export function manualSource(spaces: readonly Space[] = [], holdSpaces = false) {
  const parts: Asked<PageNode["id"] | null, TreePage>[] = [];
  const pages: Asked<readonly PageNode["id"][], readonly PageNode[]>[] = [];
  const asked: Asked<null, readonly Space[]>[] = [];
  const held = asking(asked);
  const source: TreeSource = {
    part: asking(parts),
    pages: asking(pages),
    spaces: () => (holdSpaces ? held(null) : Promise.resolve(spaces)),
  };
  return { source, parts, pages, spaces: asked };
}
