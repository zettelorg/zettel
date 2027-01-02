/** The items in their order, with neighbours that `joins` is true of as one group, and every other item as a group of its own. */
export function together<Item>(
  items: readonly Item[],
  joins: (item: Item) => boolean,
): readonly Item[][] {
  const groups: Item[][] = [];
  let isOpen = false;
  for (const item of items) {
    const isJoined = joins(item);
    const last = groups.at(-1);
    if (isJoined && isOpen && last) last.push(item);
    else groups.push([item]);
    isOpen = isJoined;
  }
  return groups;
}
