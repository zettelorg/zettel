import * as Y from "yjs";

import { aroundWrites } from "./binding";
import { inlineNodeIn, lastAttributes, setAttributes } from "./inlinePieces";

/** Whether the binding turned an existing link or mention into another one. */
const wasRewritten = (item: Y.Item, { beforeState }: Y.Transaction): boolean =>
  !item.deleted && item.id.clock < (beforeState.get(item.id.client) ?? 0);

/**
 * The binding puts a page link in front of another one by changing the page of that one and adding it
 * again behind. Whoever deletes the old link meanwhile then deletes the new one, which they never
 * saw. No command changes an inline node, so where one has changed a new one takes its place.
 */
export const InlineIdentity = aroundWrites("inlineIdentity", (write, _page, transaction) => {
  write();
  for (const { _item: item } of [...transaction.changed.keys()]) {
    const node = item && inlineNodeIn(item);
    if (!node || !wasRewritten(item, transaction)) continue;
    const { parent } = node;
    if (!(parent instanceof Y.XmlElement)) continue;
    const added = new Y.XmlElement(node.nodeName);
    const at = parent.toArray().indexOf(node);
    parent.insert(at, [added]);
    setAttributes(added, lastAttributes(node));
    parent.delete(at + 1, 1);
  }
});
