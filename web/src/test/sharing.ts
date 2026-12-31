import { parseText } from "../api/boundary";
import type {
  AccessChanged,
  Group,
  LevelSet,
  Member,
  Page,
  PublicLink,
  Space,
  WorkspaceRole,
} from "../api/types";
import type { MockHandlers } from "./api-mock";
import { daysFromNow, testId, testTime } from "./ids";
import { listOf } from "./lists";
import { whereIs } from "./pages";

const W = "/api/workspaces/{workspace_id}";

/**
 * What the spaces, the trash and the pages without an owner ask for when they open, answered with
 * nothing. For a test that is about something else and only passes through one of them. The trash
 * also listens to the workspace: call `mockSockets()` in a test that opens it.
 */
export const emptySharing: MockHandlers = {
  [`GET ${W}/spaces`]: () => listOf([]),
  [`GET ${W}/trash`]: () => ({ items: [], next: null }),
  [`GET ${W}/orphans`]: () => listOf([]),
};

/** The workspace Family, as `aWorkspace()` makes it. */
export const workspace_id = testId("WorkspaceId", 1);

/** Ana is user 1, and the one at the screen. */
export const ana = testId("UserId", 1);
export const ben = testId("UserId", 2);
export const cy = testId("UserId", 3);
export const gus = testId("UserId", 4);
export const design = testId("GroupId", 1);
export const general = testId("SpaceId", 1);
export const page_id = testId("PageId", 10);

function position(text: string): Space["position"] {
  const read = parseText("Position", text);
  if (read === null) throw new Error(`"${text}" is no position`);
  return read;
}

/** Three positions, in order. */
export const positions = [position("a0"), position("a1"), position("a2")] as const;

function aMember(user_id: Member["user_id"], display_name: string, role: WorkspaceRole): Member {
  return {
    user_id,
    display_name,
    email: `${display_name.toLowerCase()}@example.org`,
    role,
    joined_at: testTime("2026-11-02T09:00:00Z"),
    account: null,
  };
}

/** Ana the owner, Ben the admin, Cy the member and Gus the guest. */
export const family: Member[] = [
  aMember(ana, "Ana", "owner"),
  aMember(ben, "Ben", "admin"),
  aMember(cy, "Cy", "member"),
  aMember(gus, "Gus", "guest"),
];

/** The group Design, with Ben and Cy in it. */
export const groups: Group[] = [
  { id: design, name: "Design", member_ids: [ben, cy], filling: { by: "people" } },
];

/** The team space General, with full access for whoever reads it. */
export function aSpace(changes: Partial<Space> = {}): Space {
  return {
    id: general,
    kind: { kind: "team" },
    name: "General",
    icon: null,
    position: positions[0],
    level: "full",
    assistant: "open",
    ...changes,
  };
}

/** "Plan", a page under "Roadmap" in the space General, with full access for whoever reads it. */
export function aPage(changes: Partial<Page["node"]> = {}): Page {
  return {
    node: {
      id: page_id,
      kind: "page",
      space_id: general,
      placement: { at: "child", parent_id: testId("PageId", 9) },
      position: null,
      title: "Plan",
      other_names: [],
      icon: null,
      level: "full",
      updated_at: testTime("2026-12-20T10:00:00Z"),
      edited_by: null,
      is_public: false,
      ...changes,
    },
    state: { state: "live" },
    created_by: { user_id: ana, display_name: "Ana" },
    created_at: testTime("2026-12-01T10:00:00Z"),
    ...whereIs({ id: changes.id ?? page_id }),
  };
}

/**
 * A public link that Ana made three days ago and answers for: it has no name, shows the pages
 * below, has no end, nobody opened it, and the server keeps its address.
 */
export function aPublicLink(changes: Partial<PublicLink> = {}): PublicLink {
  return {
    id: testId("PublicLinkId", 1),
    settings: { name: null, shows: "page_and_below", ends_at: null },
    standing: "open",
    address: "kept",
    made_by: { user_id: ana, display_name: "Ana" },
    made_at: daysFromNow(-3),
    kept_by: { user_id: ana, display_name: "Ana" },
    opened: 0,
    last_opened_at: null,
    ...changes,
  };
}

/** What the server answers to a change of access. What the app shows comes with the list that it asks for again. */
export const accessChanged: AccessChanged = { readers: null };

/** The same for a change to the line of one person or group. */
export const levelSet: LevelSet = { now: null };
