import { errorMessage } from "@/api/errors";
import type {
  AccessLevel,
  ApiToken,
  McpWrites,
  SpaceId,
  TokenReach,
  TokenScope,
} from "@/api/types";
import { Button, Callout, Checkbox, FormError, Select, type SelectOption } from "@/ui";

import { adds, fitsInSpace, scopeOrder, scopes } from "./scopes";
import { knownSpaces, type SpaceChoice, type SpaceChoices } from "./use-spaces";

/** Where a new token is to go: nowhere yet, one space, or the whole workspace. */
export type Where =
  | { kind: "unset" }
  | { kind: "space"; space_id: SpaceId }
  | { kind: "workspace" };

const WORKSPACE = "workspace";
type Option = SpaceId | typeof WORKSPACE;

/** "a, b and c" */
function listed(parts: readonly string[]): string {
  const last = parts.at(-1) ?? "";
  return parts.length < 2 ? last : `${parts.slice(0, -1).join(", ")} and ${last}`;
}

/** Whether a token with `scope` can change anything at all, and so be asked about AI assistants. */
const canWrite = (scope: TokenScope) => scope !== "read";

/**
 * What a token with `scope` lets whoever holds it do beyond copying what it reads, each scope
 * including the ones before it. It is what an AI assistant can be talked into, once it may write.
 */
function alsoOf(scope: TokenScope): string | null {
  const parts = scopeOrder.slice(0, scopeOrder.indexOf(scope) + 1).flatMap((one) => adds[one]);
  return parts.length === 0 ? null : listed(parts);
}

/**
 * Where the token goes with this scope, whatever was chosen before the scope: one that shares or
 * administers is for the whole workspace only.
 */
export function placeOf(scope: TokenScope, where: Where): Where {
  return fitsInSpace[scope] ? where : { kind: "workspace" };
}

/**
 * What the form sends, or `null` while no place is chosen. The server refuses the consent for a
 * token that only reads, so it is never sent with one.
 */
export function chosenReach(scope: TokenScope, where: Where, mcp: McpWrites): TokenReach | null {
  const place = placeOf(scope, where);
  switch (place.kind) {
    case "unset":
      return null;
    case "space":
      return { kind: "space", space_id: place.space_id };
    case "workspace":
      return { kind: "workspace", mcp: canWrite(scope) ? mcp : "refused" };
  }
}

const consent: Record<McpWrites, boolean> = { refused: false, allowed: true };

/** The word-for-word warning of `docs/mcp.md`, and how to do with less for each scope. */
const instead: Record<TokenScope, string> = {
  read: "",
  write: "Choose one space unless you need this.",
  full: `Choose “${scopes.write.label}” and one space unless you need this.`,
  admin: `Choose “${scopes.write.label}” and one space unless you need this.`,
};

function Warning({ scope }: { scope: TokenScope }) {
  const also = alsoOf(scope);
  return (
    <Callout tone="warn">
      An AI client with this token can copy anything you can read into any page you can write, also
      one that guests read.{also !== null && ` It can also ${also}.`} A page it reads can talk it
      into that. {instead[scope]}
    </Callout>
  );
}

const optionOf = (where: Where): Option | null => {
  switch (where.kind) {
    case "unset":
      return null;
    case "space":
      return where.space_id;
    case "workspace":
      return WORKSPACE;
  }
};

/** Whether the person may change pages in a space, and so whether a program can with their token. */
const mayWrite: Record<AccessLevel, boolean> = {
  view: false,
  comment: false,
  edit: true,
  full: true,
};

const withoutRestricted = "without its restricted pages";
const fromOutside =
  "Pages there that somebody from outside the space was invited to are read, and not changed.";

/** What a token does in the one space that was chosen for it. */
function inSpace(scope: TokenScope, chosen: SpaceChoice | undefined): string {
  if (!canWrite(scope))
    return `It reads this space only, ${withoutRestricted}. It changes nothing.`;
  if (chosen !== undefined && !mayWrite[chosen.space.level]) {
    return `It reads this space only, ${withoutRestricted}. You cannot change pages in this space yourself, so a program cannot with your token either, whatever the token may do.`;
  }
  const readers = chosen?.readers ?? null;
  const whom = readers === null ? "" : ` What it writes there is ${readers}.`;
  return `It sees and writes this space only, ${withoutRestricted}.${whom} ${fromOutside}`;
}

/** What is said under the choice: who reads the space, or what the whole workspace means. */
function about(place: Where, scope: TokenScope, spaces: readonly SpaceChoice[]): string {
  if (!fitsInSpace[scope]) {
    return "A token that shares, deletes for good or administers is for the whole workspace: sharing changes who reads the pages of a space.";
  }
  const writes = canWrite(scope);
  switch (place.kind) {
    case "unset":
      return writes
        ? `In one space a program sees and writes that space only, ${withoutRestricted}. That is enough for most.`
        : `In one space a program reads that space only, ${withoutRestricted}. That is enough for most.`;
    case "space":
      return inSpace(
        scope,
        spaces.find(({ space }) => space.id === place.space_id),
      );
    case "workspace":
      return writes
        ? "It reads whatever you can read. Whoever reads a page it writes may then read what it copied from elsewhere."
        : "It reads whatever you can read, and changes nothing.";
  }
}

export interface ReachFieldsProps {
  scope: TokenScope;
  where: Where;
  onWhereChange: (where: Where) => void;
  /** The person's spaces, each with who reads it, as far as they are known. */
  spaces: SpaceChoices;
  mcp: McpWrites;
  onMcpChange: (mcp: McpWrites) => void;
  /** What the server said about where the token may go. */
  error: string | null;
}

/** What the field shows in place of a choice while there is nothing to choose from. */
const waiting: Record<Exclude<SpaceChoices["status"], "ready">, string> = {
  loading: "Loading your spaces…",
  failed: "Your spaces are not known",
};

/**
 * Where a token may go: one of the person's spaces, or the whole workspace. The whole workspace
 * is offered only next to the spaces. While those are on their way, or could not be loaded, there
 * is nothing to choose: the widest place must never be the only one because something failed.
 */
function PlaceField({ scope, where, onWhereChange, spaces }: ReachFieldsProps) {
  const place = placeOf(scope, where);
  const known = knownSpaces(spaces) ?? [];
  // A token that shares or administers is for the whole workspace, whatever the spaces are.
  const fixed = !fitsInSpace[scope];
  const options: SelectOption<Option>[] = [
    ...(fixed ? [] : known).map(({ space, name, readers }) => ({
      value: space.id,
      label: readers === null ? name : `${name} · ${readers}`,
    })),
    { value: WORKSPACE, label: "The whole workspace" },
  ];
  const unknown = fixed || spaces.status === "ready" ? null : spaces.status;
  return (
    <>
      <Select<Option>
        label="Where may it go?"
        placeholder={unknown === null ? "Choose a space, or the whole workspace" : waiting[unknown]}
        value={unknown === null ? optionOf(place) : null}
        onValueChange={(option) =>
          onWhereChange(
            option === WORKSPACE ? { kind: "workspace" } : { kind: "space", space_id: option },
          )
        }
        options={unknown === null ? options : []}
        disabled={fixed || unknown !== null}
        description={about(place, scope, known)}
      />
      {!fixed && spaces.status === "failed" && (
        <div className="flex flex-col items-start gap-2">
          <FormError>
            Your spaces could not be loaded, so there is no place to choose yet.{" "}
            {errorMessage(spaces.error)}
          </FormError>
          <Button size="sm" onClick={spaces.retry} loading={spaces.retrying}>
            Try again
          </Button>
        </div>
      )}
    </>
  );
}

/**
 * The part of the form about where a token may go, and through what: one of the person's spaces
 * or the whole workspace, and for the whole workspace whether Zettel's built-in connection for AI
 * assistants may write with it. That is asked only of a token that can write.
 *
 * The box is not a lock, and the form says so: the API and the command line never ask about it.
 */
export function ReachFields(props: ReachFieldsProps) {
  const { scope, where, mcp, onMcpChange, error } = props;
  const asked = placeOf(scope, where).kind === "workspace" && canWrite(scope);
  return (
    <div className="flex flex-col gap-3">
      <PlaceField {...props} />
      {asked && (
        <>
          <Checkbox
            label="AI assistants may write through Zettel's built-in connection"
            description="Without this, the built-in connection for AI assistants only reads with this token."
            checked={consent[mcp]}
            onCheckedChange={(checked) => onMcpChange(checked ? "allowed" : "refused")}
          />
          <Callout>
            This box is about the built-in connection only. Over the API and the ztl command line
            the token always does everything chosen above, and an assistant that can run commands
            can use those. For an assistant that should only read, choose “{scopes.read.label}”.
          </Callout>
          {consent[mcp] && <Warning scope={scope} />}
        </>
      )}
      <FormError>{error}</FormError>
    </div>
  );
}

/** What the built-in connection for AI assistants does with a token for the whole workspace. */
const aiNotes: Record<McpWrites, string> = {
  refused: "Built-in AI connection: reads only",
  allowed: "Built-in AI connection: may write",
};

export interface ReachCellProps {
  reach: ApiToken["reach"];
  /** The spaces the person can open, or `undefined` until they are known. */
  spaces: readonly SpaceChoice[] | undefined;
}

/** How the space of a token is called: by its name, as long as the person can open it. */
function spaceName(space_id: SpaceId, spaces: readonly SpaceChoice[] | undefined): string {
  if (spaces === undefined) return "One space";
  return spaces.find(({ space }) => space.id === space_id)?.name ?? "A space you cannot open";
}

/** Where a token may go, in the list. */
export function ReachCell({ reach, spaces }: ReachCellProps) {
  switch (reach.kind) {
    case "workspace":
      return (
        <span className="flex flex-col">
          <span>Whole workspace</span>
          <span className="text-xs text-ink-muted">{aiNotes[reach.mcp]}</span>
        </span>
      );
    case "space":
      return (
        <span className="flex flex-col">
          <span>{spaceName(reach.space_id, spaces)}</span>
          <span className="text-xs text-ink-muted">This space only</span>
        </span>
      );
  }
}

/** Whether to mark the token in its row, where it shows at every width. */
export function writesByAi(reach: ApiToken["reach"]): boolean {
  switch (reach.kind) {
    case "workspace":
      return consent[reach.mcp];
    case "space":
      return false;
  }
}
