import { MailPlus, Plus, Search } from "lucide-react";
import { useId, useState } from "react";

import type { AccessLevel } from "@/api/types";
import { Button, FormError, Icon, Select, Spinner, TextField } from "@/ui";

import { candidates, granteeKey, looksLikeEmail, type Candidate } from "./grantees";
import { levelNames, levelsFor } from "./levels";
import type { DirectoryState } from "./queries";
import type { Grants } from "./use-grants";

/** More matches than this are not listed: typing on narrows them down. */
const mostShown = 6;

const levelOptions = levelsFor("member").map((value) => ({ value, label: levelNames[value] }));

export interface AddPeopleProps {
  /** The workspace's people and groups, each list as far as it is loaded. */
  people: DirectoryState;
  /** The keys of whoever is given access on this list already. */
  taken: ReadonlySet<string>;
  /** The keys of whoever has a line in the list, which says what becomes of a change to them. */
  listed: ReadonlySet<string>;
  /** Whether a change to the grantee with this key is on its way. */
  pending: Grants["pending"];
  /** What was not done, by the key of the grantee, in whole sentences. */
  failures: Grants["failures"];
  onAdd: (candidate: Candidate, level: AccessLevel) => void;
  /** Offers a guest invite for an address that belongs to nobody here. Not for a space. */
  onInviteGuest?: ((email: string) => void) | undefined;
}

/** A list that could not be loaded is said, with a way to ask again: it is not "no matches". */
function Unknown({ people }: Pick<AddPeopleProps, "people">) {
  const failed = [
    { what: "the members", query: people.members },
    { what: "the groups", query: people.groups },
  ].filter(({ query }) => query.data === undefined && query.error !== null);
  return failed.map(({ what, query }) => (
    <FormError key={what}>
      Could not load {what}, so they cannot be found here.{" "}
      <button type="button" className="font-medium underline" onClick={() => void query.refetch()}>
        Try again
      </button>
    </FormError>
  ));
}

/** A guest never gets full access, so that choice adds nobody who is one. */
function refusedFor({ who }: Candidate, level: AccessLevel): string | null {
  return who === "guest" && level === "full"
    ? "A guest cannot have full access. Choose another level."
    : null;
}

interface MatchProps {
  candidate: Candidate;
  /** Why this one cannot be added as things are, or `null`. */
  refused: string | null;
  onPick: (candidate: Candidate) => void;
}

/**
 * One match. The button shows the name and is called "Add" and the name; the line under it
 * describes it, and its click reaches over the whole row.
 */
function Match({ candidate, refused, onPick }: MatchProps) {
  const detailId = useId();
  return (
    <li className="relative flex items-center gap-2.5 rounded-sm px-2 py-1 has-[button:not([aria-disabled])]:hover:bg-hover">
      <Icon icon={Plus} className="text-ink-muted" />
      <span className="min-w-0 flex-1">
        <button
          type="button"
          aria-label={`Add ${candidate.name}`}
          aria-describedby={detailId}
          aria-disabled={refused !== null || undefined}
          className="block max-w-full truncate text-left text-sm font-medium text-ink -outline-offset-2 after:absolute after:inset-0 after:rounded-sm aria-disabled:cursor-not-allowed aria-disabled:text-ink-muted"
          onClick={() => {
            if (refused === null) onPick(candidate);
          }}
        >
          <bdi>{candidate.name}</bdi>
        </button>
        <span id={detailId} className="block truncate text-xs text-ink-muted">
          {refused ?? candidate.detail}
        </span>
      </span>
    </li>
  );
}

interface MatchesProps extends Pick<AddPeopleProps, "people" | "taken" | "onInviteGuest"> {
  typed: string;
  found: readonly Candidate[];
  level: AccessLevel;
  onPick: (candidate: Candidate) => void;
}

/** "Ben", "Ben and Design", "Ben, Cy and Design". */
function listed(names: readonly string[]): string {
  const last = names.at(-1) ?? "";
  return names.length < 2 ? last : `${names.slice(0, -1).join(", ")} and ${last}`;
}

/**
 * What to say when nothing can be offered for what was typed. "Nobody matches" is said only when
 * that is known: somebody who is on the list already matches, and a list that did not load may
 * hold whoever was meant.
 */
function nothingToOffer({
  typed,
  people,
  taken,
}: Omit<MatchesProps, "found" | "onPick" | "level">) {
  const already = candidates(typed, people.directory, new Set()).filter(({ grantee }) =>
    taken.has(granteeKey(grantee)),
  );
  if (already.length > 0) {
    const names = listed(already.map(({ name }) => name));
    return `${names} ${already.length === 1 ? "is" : "are"} on the list already. Change the level there.`;
  }
  const { members, groups } = people.directory;
  if (members === undefined || groups === undefined) {
    return `Nothing matches “${typed.trim()}” among what could be loaded. Whether it is somebody here is not known.`;
  }
  return `Nobody here matches “${typed.trim()}”.`;
}

function Matches({ typed, found, level, people, taken, onPick, onInviteGuest }: MatchesProps) {
  const loading = people.members.isPending || people.groups.isPending;
  const email = typed.trim();
  const nothing = !loading && found.length === 0;
  const said = nothing ? nothingToOffer({ typed, people, taken }) : "";
  // Only when the members are known and none of them has the address.
  const offerGuest =
    onInviteGuest !== undefined && said.startsWith("Nobody here") && looksLikeEmail(email);
  const more = found.length - mostShown;
  return (
    <div className="flex flex-col gap-1">
      <ul aria-label="People and groups that match" className="flex flex-col">
        {found.slice(0, mostShown).map((candidate) => (
          <Match
            key={granteeKey(candidate.grantee)}
            candidate={candidate}
            refused={refusedFor(candidate, level)}
            onPick={onPick}
          />
        ))}
      </ul>
      <p role="status" className="px-2.5 text-xs text-pretty text-ink-muted">
        {loading && "Looking up people and groups…"}
        {!loading && more > 0 && `${more} more match. Keep typing to find them.`}
        {!offerGuest && said}
      </p>
      {offerGuest && (
        <div className="flex flex-col items-start gap-1.5 px-2.5">
          <p className="text-xs text-pretty text-ink-muted">
            Nobody here has this address. A guest invite lets one person open this page, and nothing
            else.
          </p>
          <Button iconStart={<Icon icon={MailPlus} />} onClick={() => onInviteGuest(email)}>
            Invite {email} as a guest…
          </Button>
        </div>
      )}
    </div>
  );
}

interface AskedProps extends Pick<AddPeopleProps, "pending" | "failures"> {
  asked: readonly Candidate[];
}

/** Whoever was asked for and is not on the list yet: on their way, or refused. */
function Asked({ asked, pending, failures }: AskedProps) {
  return asked.map((candidate) => {
    const row = granteeKey(candidate.grantee);
    if (pending(row)) {
      return (
        <p key={row} className="flex items-center gap-2 text-sm text-ink-muted">
          <Spinner size="sm" label={null} />
          <span role="status">Adding {candidate.name}…</span>
        </p>
      );
    }
    const failure = failures.get(row);
    return failure === undefined ? null : <FormError key={row}>{failure}</FormError>;
  });
}

/**
 * Finds people and groups by what is typed and gives them a level. Somebody is on the list only
 * once the server has put them there: until then this says that they are being added.
 */
export function AddPeople({
  people,
  taken,
  listed,
  pending,
  failures,
  onAdd,
  onInviteGuest,
}: AddPeopleProps) {
  const [typed, setTyped] = useState("");
  const [level, setLevel] = useState<AccessLevel>("view");
  const [asked, setAsked] = useState<readonly Candidate[]>([]);
  const found = candidates(typed, people.directory, taken);
  const pick = (candidate: Candidate) => {
    const key = granteeKey(candidate.grantee);
    setAsked((before) => [...before.filter((one) => granteeKey(one.grantee) !== key), candidate]);
    setTyped("");
    onAdd(candidate, level);
  };
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-start gap-2">
        <TextField
          className="flex-1"
          label="Add people or groups"
          hideLabel
          placeholder="Add by name, group or email address"
          iconStart={<Icon icon={Search} />}
          value={typed}
          onValueChange={setTyped}
          autoComplete="off"
          spellCheck={false}
        />
        <Select
          // A text field is a little taller than a select: this puts their middles in one line.
          className="mt-0.5 shrink-0"
          label="Access for whoever you add"
          hideLabel
          value={level}
          onValueChange={setLevel}
          options={levelOptions}
        />
      </div>
      <Unknown people={people} />
      {typed.trim() !== "" && (
        <Matches
          typed={typed}
          found={found}
          level={level}
          people={people}
          taken={taken}
          onPick={pick}
          onInviteGuest={
            onInviteGuest &&
            ((email) => {
              // The address goes on into the invite's form, so the search starts empty again.
              setTyped("");
              onInviteGuest(email);
            })
          }
        />
      )}
      <Asked
        asked={asked.filter(({ grantee }) => !listed.has(granteeKey(grantee)))}
        pending={pending}
        failures={failures}
      />
    </div>
  );
}
