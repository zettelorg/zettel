import type { QueryClient, QueryKey } from "@tanstack/react-query";

/**
 * Shows a change in a cached answer before the server has taken it, and returns how to take it
 * back. Call it in `onMutate`, the result in `onError`, and ask the server again once the request
 * has settled. Only for changes that are harmless to show too early: never for a role, a removal
 * or anything a person would act on.
 */
export async function showAtOnce<Data>(
  client: QueryClient,
  key: QueryKey,
  change: (now: Data) => Data,
): Promise<() => void> {
  // An answer that is on its way would put the old state back.
  await client.cancelQueries({ queryKey: key });
  const before = client.getQueryData<Data>(key);
  if (before === undefined) return () => undefined;
  client.setQueryData<Data>(key, change(before));
  return () => {
    client.setQueryData<Data>(key, before);
  };
}
