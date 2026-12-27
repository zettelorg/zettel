/**
 * Asks for more rows of a list, and puts the focus on the first of them once they are drawn. The
 * button that asked is often gone by then, when the last part has come, and the focus with it:
 * whoever went through the list by keyboard would start again at the top of the screen.
 */
export async function showMore(
  list: HTMLElement | null,
  more: () => Promise<unknown>,
): Promise<void> {
  const before = list?.children.length ?? 0;
  await more();
  // After the rows are drawn, which follows the answer.
  requestAnimationFrame(() => {
    const row = list?.children[before];
    if (!(row instanceof HTMLElement)) return;
    // What the row leads to, or the row itself, which then has to take the focus.
    (row.querySelector<HTMLElement>("a[href], button") ?? row).focus();
  });
}
