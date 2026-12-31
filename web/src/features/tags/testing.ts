import { screen, within } from "@testing-library/react";
import { vi } from "vitest";

import type { BlockColor, PageNode, Tag, TagId } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { HELD_KEY_MS } from "@/lib/one-press";
import { addressOf, openApp, W } from "@/test/workspace";

const P = `${W}/pages/{page_id}`;

export const aTag = (n: number, name: string, color: BlockColor = "blue"): Tag => ({
  id: testId("TagId", n),
  name,
  color,
});

export const work = aTag(1, "Work", "blue");
export const home = aTag(2, "Home", "green");
export const ideas = aTag(3, "Ideas", "amber");

/** The page the tests of tags are about. */
export const plan = aNode(7, { title: "Plan" });

const byName = (one: Tag, other: Tag) =>
  one.name.toLowerCase().localeCompare(other.name.toLowerCase());

/**
 * A server that keeps tags as the real one does: the tags of the workspace by name, those of each
 * page by name, tagging twice changes nothing, and a new tag gets the next id.
 */
export function tagServer(tags: readonly Tag[] = [home, ideas, work], on: readonly Tag[] = []) {
  const all = new Map(tags.map((tag) => [tag.id, tag]));
  const onPage = new Set<TagId>(on.map(({ id }) => id));
  let made = 100;
  const sorted = (some: Iterable<Tag>) => [...some].sort(byName);
  /** The names of the tags on the page. */
  const names = () =>
    sorted([...onPage].flatMap((id) => all.get(id) ?? [])).map(({ name }) => name);
  const handlers: MockHandlers = {
    [`GET ${W}/tags`]: ({ query }) => {
      const part = query["name"]?.toLowerCase() ?? "";
      return listOf(sorted(all.values()).filter(({ name }) => name.toLowerCase().includes(part)));
    },
    [`POST ${W}/tags`]: ({ body }) => {
      const name = body.name.trim();
      const taken = [...all.values()].some((tag) => tag.name.toLowerCase() === name.toLowerCase());
      if (taken) return apiFailure("conflict", { field: "name", message: "a tag has this name" });
      made += 1;
      const tag = aTag(made, name, body.color ?? "grey");
      all.set(tag.id, tag);
      return tag;
    },
    [`GET ${P}/tags`]: () => listOf(sorted([...onPage].flatMap((id) => all.get(id) ?? []))),
    [`PUT ${P}/tags/{tag_id}`]: ({ path }) => {
      if (!all.has(path.tag_id)) return apiFailure("not_found");
      onPage.add(path.tag_id);
      return { id: path.page_id, tags: names() };
    },
    [`DELETE ${P}/tags/{tag_id}`]: ({ path }) => {
      onPage.delete(path.tag_id);
      return { id: path.page_id, tags: names() };
    },
  };
  return {
    handlers,
    /** The names of the tags on the page, as the server has them. */
    onPage: names,
    /** Somebody else makes, changes or deletes a tag, or tags the page. */
    put: (tag: Tag) => all.set(tag.id, tag),
    drop: (tag: Tag) => {
      all.delete(tag.id);
      onPage.delete(tag.id);
    },
    tag: (tag: Tag) => onPage.add(tag.id),
  };
}

export type TagServer = ReturnType<typeof tagServer>;

/** A page as a reader of `level` has it. */
export const planFor = (level: PageNode["level"]): PageNode => ({ ...plan, level });

/** Opens the page on a server with these tags, and waits for its row of tags. */
export async function openPlan(
  server: TagServer,
  options: Partial<Parameters<typeof openApp>[0]> = {},
) {
  const app = await openApp({
    pages: [plan],
    at: addressOf(plan),
    ...options,
    more: { ...server.handlers, ...options.more },
  });
  const tags = await screen.findByRole("region", { name: "Tags" });
  return { ...app, tags };
}

/** The field that a tag is typed into. */
export const tagField = () => screen.findByRole("combobox", { name: "Add a tag" });

/** The names on the chips, in the order they are drawn. */
export const chipNames = (tags: HTMLElement) =>
  within(tags)
    .queryAllByRole("listitem")
    .map((chip) => chip.textContent);

/**
 * For presses that are each one of their own: the result lets time pass without the test waiting
 * for it, as much as lies between two such presses unless it is told how much.
 */
export function slowHands(): (ms?: number) => void {
  const real = Date.now.bind(Date);
  let ahead = 0;
  vi.spyOn(Date, "now").mockImplementation(() => real() + ahead);
  return (ms = HELD_KEY_MS) => {
    ahead += ms;
  };
}
