/** A list as the server answers with it, where all of it fits into one answer. */
export function listOf<Item>(items: readonly Item[]): { items: Item[]; next: null } {
  return { items: [...items], next: null };
}
