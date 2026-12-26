import type { Grantee, Group, Member, WorkspaceRole } from "@/api/types";

/** One text per grantee, to tell them apart and to find them again. */
export function granteeKey(grantee: Grantee): string {
  switch (grantee.kind) {
    case "everyone":
      return "everyone";
    case "user":
      return `user:${grantee.user_id}`;
    case "group":
      return `group:${grantee.group_id}`;
  }
}

/**
 * What kind of grantee a line is about. For a person it is their role when the members are
 * known, and `person` when they are not: nothing is assumed about somebody unknown.
 */
export type Who = "everyone" | "group" | "person" | WorkspaceRole;

/**
 * The people and groups of the workspace as far as they are loaded. `undefined` is a list that
 * is not known, which is not the same as an empty one.
 */
export interface Directory {
  members: readonly Member[] | undefined;
  groups: readonly Group[] | undefined;
  /** The name of the workspace, for "Everyone in Family". */
  everyone: string;
}

/** Somebody a page or a space can be shared with. */
export interface Candidate {
  grantee: Grantee;
  name: string;
  /** A second line that tells two of the same name apart. */
  detail: string;
  who: Who;
}

export function everyoneIn(workspace: string): string {
  return `Everyone in ${workspace}`;
}

export function memberCount(count: number): string {
  return count === 1 ? "1 member" : `${count} members`;
}

function has(text: string, wanted: string): boolean {
  return text.toLocaleLowerCase().includes(wanted);
}

function everyone(workspace: string): Candidate {
  return {
    grantee: { kind: "everyone" },
    name: everyoneIn(workspace),
    detail: "All members, but not guests",
    who: "everyone",
  };
}

function ofGroup({ id, name, member_ids }: Group): Candidate {
  return {
    grantee: { kind: "group", group_id: id },
    name,
    detail: `Group · ${memberCount(member_ids.length)}`,
    who: "group",
  };
}

function ofMember({ user_id, display_name, email, role }: Member): Candidate {
  return {
    grantee: { kind: "user", user_id },
    name: display_name,
    detail: role === "guest" ? `Guest · ${email}` : email,
    who: role,
  };
}

/**
 * Whoever matches what was typed: groups, then people, and everyone in the workspace last, so
 * that the widest choice is never the one under the pointer. `taken` holds the keys of
 * those who are on the list already. Nothing typed matches nobody: the whole workspace is no
 * answer to an empty question.
 */
export function candidates(
  typed: string,
  { members = [], groups = [], everyone: workspace }: Directory,
  taken: ReadonlySet<string>,
): Candidate[] {
  const wanted = typed.trim().toLocaleLowerCase();
  if (wanted === "") return [];
  const all = [
    ...groups.filter(({ name }) => has(name, wanted)).map(ofGroup),
    ...members
      .filter(({ display_name, email }) => has(`${display_name}\n${email}`, wanted))
      .map(ofMember),
    ...[everyone(workspace)].filter(({ name }) => has(name, wanted)),
  ];
  return all.filter(({ grantee }) => !taken.has(granteeKey(grantee)));
}

/** Whether `typed` is an address somebody could be invited by, as the server reads one. */
export function looksLikeEmail(typed: string): boolean {
  return /^[^\s@]+@[^\s@]+$/.test(typed.trim());
}
