import { focusShown } from "./focus";
/**
 * Asks for more rows of a list, and puts the focus on the first of them once it is drawn. The
 * button that asked is often gone by then, when the last part has come, and the focus with it:
 * whoever went through the list by keyboard would start again at the top of the screen.
 *
 * When the row is drawn is not known: before the answer is given here, after it, or many frames
 * later on a slow machine. So the list is watched until the row is in it. Somebody who has put
 * the focus somewhere else meanwhile keeps it there.
 */
export async function showMore(
  list: HTMLElement | null,
  more: () => Promise<{ isError: boolean }>,
): Promise<void> {
  if (list === null) {
    await more();
    return;
  }
  const before = list.children.length;
  const asker = document.activeElement;
  const watch = new MutationObserver(() => {
    const row = list.children[before];
    if (!(row instanceof HTMLElement)) return;
    watch.disconnect();
    const now = document.activeElement;
    if (now !== asker && now !== null && now !== document.body) return;
    // What the row leads to, or the row itself, which then has to take the focus.
    focusShown(row.querySelector<HTMLElement>("a[href], button") ?? row);
  });
  watch.observe(list, { childList: true });
  let failed = true;
  try {
    failed = (await more()).isError;
  } finally {
    // No row will come of this, and one that comes for another reason is not what was asked for.
    if (failed) watch.disconnect();
  }
}
