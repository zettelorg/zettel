import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import type { Member, PageId, UserId, WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { type PeopleDirectory, type PersonEntry, usePresence } from "@/editor";
import { useNamedInComments } from "@/features/comments";
import { membersQuery } from "@/features/sharing";

/** How many people a search offers, so that the pages below them are still in view. */
const OFFERED = 6;

/**
 * The people whose name has every word of `query`, those whose name begins with it first, and the
 * others by name.
 */
export function searchPeople(people: readonly PersonEntry[], query: string): PersonEntry[] {
  const words = query.toLocaleLowerCase().split(/\s+/u).filter(Boolean);
  const [first = ""] = words;
  const lower = ({ name }: PersonEntry) => name.toLocaleLowerCase();
  const rank = (person: PersonEntry) => (lower(person).startsWith(first) ? 0 : 1);
  return people
    .filter((person) => words.every((word) => lower(person).includes(word)))
    .sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name))
    .slice(0, OFFERED);
}

/**
 * Whom somebody may be offered. **Nobody whom the server does not name to them**: a member gets the
 * members as the server lists them, and a guest, whom it would refuse that list, only `seen`, also
 * while the browser still holds the list from when they were a member.
 */
export function offeredTo(
  role: WorkspaceRole,
  members: readonly Member[] | undefined,
  seen: readonly PersonEntry[],
): readonly PersonEntry[] {
  switch (role) {
    case "guest":
      return seen;
    case "member":
    case "admin":
    case "owner":
      return (
        members?.map(({ user_id, display_name, email }) => {
          return { id: user_id, name: display_name, hint: email };
        }) ?? seen
      );
  }
}

/** The same names with those of `people`: the same map while there is no other name in it. */
function withNames(
  names: ReadonlyMap<UserId, string>,
  people: readonly PersonEntry[],
): ReadonlyMap<UserId, string> {
  if (people.every(({ id, name }) => names.get(id) === name)) return names;
  return new Map([...names, ...people.map(({ id, name }) => [id, name] as const)]);
}

/** Whom a guest sees all the same: who else is on the page, and who is named in its comments. */
function useSeenHere(page: PageId): readonly PersonEntry[] {
  const present = usePresence(page);
  const named = useNamedInComments(page);
  return useMemo(() => {
    const seen = new Map<UserId, PersonEntry>();
    for (const { user_id: id, name } of present) seen.set(id, { id, name, hint: "" });
    for (const { user_id: id, display_name: name } of named) seen.set(id, { id, name, hint: "" });
    return [...seen.values()];
  }, [present, named]);
}

/**
 * The people who can be mentioned on a page, and what those who were are called. It is the same
 * object for as long as the page is, as the directory of pages is.
 */
export function usePeople(page: PageId): PeopleDirectory {
  const { user_id: me, display_name: myName } = useMe();
  const { id: workspace, role } = useWorkspace();
  const { data: members } = useQuery({
    ...membersQuery(workspace),
    enabled: role !== "guest",
    // `members_changed` says when it is another list.
    staleTime: Infinity,
    // Without the list few are offered, and the page works all the same.
    meta: { handles: "all" },
  });
  const seen = useSeenHere(page);
  const known = useMemo(() => offeredTo(role, members, seen), [role, members, seen]);
  // Whoever writes is among them: a page says who does what, and that can be they themselves.
  const people = useMemo(
    () =>
      known.some(({ id }) => id === me) ? known : [...known, { id: me, name: myName, hint: "" }],
    [known, me, myName],
  );
  // A name that was seen stays known while the page is shown: a guest is told no other one, and
  // "@Ben" in the text is not somebody else because Ben has closed the page.
  const [names, setNames] = useState<ReadonlyMap<UserId, string>>(() =>
    withNames(new Map(), people),
  );
  const allNames = withNames(names, people);
  if (allNames !== names) setNames(allNames);
  const now = useRef({ people, names });
  const listeners = useRef(new Set<() => void>());
  useEffect(() => {
    now.current = { people, names };
    for (const listener of [...listeners.current]) listener();
  }, [people, names]);
  return useMemo<PeopleDirectory>(
    () => ({
      find: (id) => now.current.names.get(id) ?? null,
      subscribe: (listener) => {
        listeners.current.add(listener);
        return () => listeners.current.delete(listener);
      },
      search: (query) => searchPeople(now.current.people, query),
    }),
    [],
  );
}
