import type { QueryClient, QueryKey } from "@tanstack/react-query";

/**
 * Shows a change in a cached answer before the server has taken it, and returns how to take it
 * back. Call it in `onMutate`, the result in `onError`, and ask the server again once the request
 * has settled. Only for changes that are harmless to show too early: never for a role, a removal
 * or anything a person would act on.
 *
 * `takeBack` undoes this one change in whatever the answer holds by then. Putting an earlier copy
 * back instead would also undo every change that was made after it.
 */
export async function showAtOnce<Data>(
  client: QueryClient,
  key: QueryKey,
  change: (now: Data) => Data,
  takeBack: (now: Data) => Data,
): Promise<() => void> {
  // An answer that is on its way would put the old state back.
  await client.cancelQueries({ queryKey: key });
  const apply = (step: (now: Data) => Data) => {
    client.setQueryData<Data>(key, (now) => (now === undefined ? now : step(now)));
  };
  apply(change);
  return () => apply(takeBack);
}
