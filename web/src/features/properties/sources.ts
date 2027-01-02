import {
  keepPreviousData,
  queryOptions,
  skipToken,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useDeferredValue } from "react";

import { parseId } from "@/api/boundary";
import { today } from "@/api/days";
import { keys } from "@/api/keys";
import { beginningOf } from "@/api/list";
import { request } from "@/api/request";
import type {
  PageId,
  PageNode,
  Person,
  Property,
  PropertyOption,
  PropertyValue,
  RelatedPage,
  Tag,
  WorkspaceId,
} from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { membersQuery } from "@/features/sharing";
import { colorFor, tagsQuery } from "@/features/tags";
import { useTree } from "@/features/tree";

import type { Item } from "./choices";
import type { Known } from "./read";

/** Something to choose, with what it is drawn by. */
export type Choosable = Item &
  (
    | { is: "option"; thing: PropertyOption }
    | { is: "tag"; thing: Tag }
    | { is: "person"; thing: Person }
    | { is: "page"; thing: RelatedPage }
  );

const W = "/api/workspaces/{workspace_id}";

const ofOption = (thing: PropertyOption): Choosable => ({
  is: "option",
  thing,
  id: thing.id,
  name: thing.name,
});
const ofTag = (thing: Tag): Choosable => ({ is: "tag", thing, id: thing.id, name: thing.name });
const ofPerson = (thing: Person): Choosable => ({
  is: "person",
  thing,
  id: thing.user_id,
  name: thing.display_name,
});
const ofPage = (thing: RelatedPage): Choosable => ({
  is: "page",
  thing,
  id: thing.id,
  name: thing.title || "Untitled",
});

type OfId = (id: string, title: string) => Choosable | null;

const optionOfId: OfId = (text) => {
  const id = parseId("OptionId", text);
  return id && ofOption({ id, name: "An option that is gone", color: "grey" });
};
const ofId: Partial<Record<Property["kind"], OfId>> = {
  select: optionOfId,
  multi_select: optionOfId,
  tags: (text) => {
    const id = parseId("TagId", text);
    return id && ofTag({ id, name: "A tag that is gone", color: "grey" });
  },
  person: (text) => {
    const user_id = parseId("UserId", text);
    return user_id && ofPerson({ user_id, display_name: "Somebody" });
  },
  relation: (text, title) => {
    const id = parseId("PageId", text);
    return id && ofPage({ id, title, icon: null, kind: "page", state: "live" });
  },
};

/**
 * Something of which only the id is known here, as a thing to choose: so it can be taken out, and stays if nobody does. `null`
 * for what is no id. Of a page, `title` says what it is called.
 */
export const namedThing = (kind: Property["kind"], id: string, title: string): Choosable | null =>
  ofId[kind]?.(id, title) ?? null;

/** What a value names, as things to choose: they can be taken out again, whatever else is offered. */
export function chosenIn(value: PropertyValue | null): Choosable[] {
  switch (value?.kind) {
    case "select":
      return [ofOption(value.option)];
    case "multi_select":
      return value.options.map(ofOption);
    case "tags":
      return value.tags.map(ofTag);
    case "person":
      return value.people.map(ofPerson);
    case "relation":
      return value.pages.map(ofPage);
    case undefined:
    case "text":
    case "url":
    case "number":
    case "checkbox":
    case "date":
      return [];
  }
}

/** What was chosen, by its sort. A list holds one sort at a time, and here is where the types say so. */
const sorted = (chosen: readonly Choosable[]) =>
  [
    chosen.flatMap((one) => (one.is === "option" ? [one.thing] : [])),
    chosen.flatMap((one) => (one.is === "tag" ? [one.thing] : [])),
    chosen.flatMap((one) => (one.is === "person" ? [one.thing] : [])),
    chosen.flatMap((one) => (one.is === "page" ? [one.thing] : [])),
  ] as const;

/** A value of the kind with exactly these things in it. `was` says whether there are pages that nobody names here. */
export function valueOf(
  kind: Property["kind"],
  chosen: readonly Choosable[],
  was: PropertyValue | null,
): PropertyValue | null {
  const has_hidden = was?.kind === "relation" && was.has_hidden;
  return chosen.length === 0 && !has_hidden ? null : filled(kind, chosen, has_hidden);
}

function filled(
  kind: Property["kind"],
  chosen: readonly Choosable[],
  has_hidden: boolean,
): PropertyValue | null {
  const [options, tags, people, pages] = sorted(chosen);
  const [option] = options;
  switch (kind) {
    case "select":
      return option === undefined ? null : { kind, option };
    case "multi_select":
      return { kind, options };
    case "tags":
      return { kind, tags };
    case "person":
      return { kind, people };
    case "relation":
      return { kind, pages, has_hidden };
    case "text":
    case "url":
    case "number":
    case "checkbox":
    case "date":
      return null;
  }
}

/** The people who can be named: the members, or for a guest, whom the server tells no list, those they have seen. */
export function usePeopleToName(seen: readonly Person[]): readonly Person[] {
  const { id, role } = useWorkspace();
  const me = useMe();
  const members = useQuery({
    ...membersQuery(id),
    enabled: role !== "guest",
    meta: { handles: "all" },
  }).data;
  const listed: readonly Person[] = role === "guest" ? seen : (members ?? seen);
  const people = [{ user_id: me.user_id, display_name: me.display_name }, ...listed];
  return people.filter((one, at) => people.findIndex((p) => p.user_id === one.user_id) === at);
}

/** What the names in a pasted text can mean. */
export function useKnown(seen: readonly Person[]): Known {
  const people = usePeopleToName(seen);
  const tags = useQuery(tagsQuery(useWorkspace().id)).data ?? [];
  return { people, tags };
}

const latestFirst = (a: PageNode, b: PageNode) => (a.updated_at < b.updated_at ? 1 : -1);
const related = ({ id, title, icon, kind }: PageNode): RelatedPage => ({
  id,
  title,
  icon,
  kind,
  state: "live",
});

/** The rows of a database whose titles have the words, for a relation that is about it. */
const offeredRows = (workspace_id: WorkspaceId, page_id: PageId | undefined, words: string) =>
  queryOptions({
    queryKey: [...keys.databases(workspace_id), "offered", page_id, words],
    queryFn:
      page_id === undefined
        ? skipToken
        : ({ signal }) =>
            beginningOf(
              request(
                `POST ${W}/databases/{page_id}/search`,
                {
                  path: { workspace_id, page_id },
                  body: {
                    today: today(),
                    limit: 30,
                    columns: [],
                    ...(words !== "" && {
                      filters: [{ field: "title", is: "contains", value: words }],
                    }),
                  },
                },
                signal,
              ),
            ),
    placeholderData: keepPreviousData,
  });

/** The pages that a relation offers: rows of the database that it is about, or any page of the workspace. */
function usePagesToName({ kind, relates_to }: Property, typed: string): RelatedPage[] {
  const { id: workspace } = useWorkspace();
  const tree = useTree();
  const words = useDeferredValue(typed.trim());
  const isWanted = kind === "relation";
  const rows = useQuery(offeredRows(workspace, isWanted ? relates_to : undefined, words));
  if (!isWanted) return [];
  if (relates_to !== undefined) return (rows.data ?? []).map(related);
  return tree.status === "ready" ? [...tree.tree.byId.values()].sort(latestFirst).map(related) : [];
}

/** Makes an option under a name, at the end of the list. */
export const makeOption = (
  workspace_id: WorkspaceId,
  property_id: Property["id"],
  name: string,
): Promise<PropertyOption> =>
  request(`POST ${W}/properties/{property_id}/options`, {
    path: { workspace_id, property_id },
    body: { name },
  });

export interface Source {
  items: readonly Choosable[];
  /** Makes one under a name. Without it there is only what is offered. */
  make: ((name: string) => Promise<Choosable>) | null;
}

/** What can be chosen for a property. `typed` narrows down the pages, of which there are too many to have them all. */
export function useSource(property: Property, typed: string, seen: readonly Person[]): Source {
  const { id: workspace_id, role } = useWorkspace();
  const client = useQueryClient();
  const { kind } = property;
  const people = usePeopleToName(seen);
  const tags = useQuery({ ...tagsQuery(workspace_id), enabled: kind === "tags" }).data ?? [];
  const pages = usePagesToName(property, typed);
  switch (kind) {
    case "select":
    case "multi_select":
      return {
        items: (property.options ?? []).map(ofOption),
        make: async (name) => {
          const made = await makeOption(workspace_id, property.id, name);
          void client.invalidateQueries({ queryKey: keys.properties(workspace_id) });
          return ofOption(made);
        },
      };
    case "tags":
      return {
        items: tags.map(ofTag),
        make:
          role === "guest"
            ? null
            : async (name) =>
                ofTag(
                  await request(`POST ${W}/tags`, {
                    path: { workspace_id },
                    body: { name, color: colorFor(name) },
                  }),
                ),
      };
    case "person":
      return { items: people.map(ofPerson), make: null };
    case "relation":
      return { items: pages.map(ofPage), make: null };
    case "text":
    case "url":
    case "number":
    case "checkbox":
    case "date":
      return { items: [], make: null };
  }
}
