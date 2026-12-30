import type { PageNode, Space, TreePage } from "@/api/types";
import { testId } from "@/test/ids";

import type { TreeSource } from "./load";
import type { TreeParent } from "./model";

export {
  aChild,
  aDetached,
  aNode,
  aPart,
  asMade,
  aSpace,
  manyNodes,
  testPosition,
} from "@/test/pages";

export const inSpace = (n: number): TreeParent => ({ in: "space", space_id: testId("SpaceId", n) });
export const inPage = (n: number): TreeParent => ({ in: "page", page_id: testId("PageId", n) });
export const shared: TreeParent = { in: "shared" };

/** A question the code under test asked, for the test to answer when it likes. */
export interface Asked<Question, Answer> {
  question: Question;
  answer(value: Answer): Promise<void>;
  fail(error: Error): Promise<void>;
}

/**
 * Lets what follows an answer happen before the test goes on. It waits turns of the promise queue
 * and no time, so it works under a faked clock. Far more turns than any chain here takes: with
 * just enough, one more `await` anywhere between a request and its answer fails a test.
 */
export async function settled(): Promise<void> {
  for (let turn = 0; turn < 200; turn += 1) await Promise.resolve();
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
