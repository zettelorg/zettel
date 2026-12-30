import type { SsoRuleOutcome, SsoRulePlace, SsoRulePreview, WorkspaceRole } from "@/api/types";
import { Callout } from "@/ui";

const asRole: Record<WorkspaceRole, string> = {
  owner: "an owner",
  admin: "an admin",
  member: "a member",
  guest: "a guest",
};

/** What a rule does for somebody, after their name. */
function said(outcome: SsoRuleOutcome): string {
  switch (outcome.what) {
    case "joins":
      return `joins the workspace as ${asRole[outcome.role]}`;
    case "gets_role":
      return `is ${asRole[outcome.to]} from then on, and no longer ${asRole[outcome.from]}`;
    case "leaves":
      return "loses their place in the workspace, with their API tokens and private pages there";
    case "joins_group":
      return `joins the group ${outcome.group}`;
    case "leaves_group":
      return `leaves the group ${outcome.group}`;
  }
}

/** What there is to know about where the rule leads, before anything about people. */
const places: Record<SsoRulePlace, string | null> = {
  there: null,
  will_be_made: "The workspace is made now, and you are its owner.",
  no_workspace:
    "There is no workspace with this address, so the rule does nothing. Only an admin of this server can make one with it.",
  no_group:
    "The workspace has no group of this name, so the rule does nothing until an admin there makes it.",
};

/** One person can join a workspace and two of its groups. */
const things = (count: number) => (count === 1 ? "1 thing" : `${count} things`);
const people = (count: number) => (count === 1 ? "1 person" : `${count} people`);

/** What a change of the rules would do, before anybody says yes to it. */
export function RulePreview({ preview }: { preview: SsoRulePreview }) {
  const { place, effects, effect_count: count, people_count: affected, unknown } = preview;
  const note = places[place];
  return (
    <section aria-label="What it does" className="grid gap-3 text-sm">
      {note !== null && (
        <Callout tone={place === "will_be_made" ? "neutral" : "warn"}>{note}</Callout>
      )}
      {count === 0 ? (
        <p>Nobody gets or loses anything by it now.</p>
      ) : (
        <>
          <p className="font-medium">
            It changes {things(count)} for {people(affected)}:
          </p>
          <ul className="max-h-60 divide-y divide-line overflow-y-auto border-y border-line">
            {effects.map(({ user_id: id, display_name: name, outcome }) => (
              <li key={`${id} ${said(outcome)}`} className="py-2 wrap-anywhere">
                <strong className="font-semibold">{name}</strong> {said(outcome)}.
              </li>
            ))}
          </ul>
          {count > effects.length && <p>And {things(count - effects.length)} more.</p>}
        </>
      )}
      <p className="text-ink-muted">
        This goes by the groups that the provider named last for each person, and happens when you
        say yes. What is newer there counts as soon as it is asked again, or they sign in.
        {unknown > 0 &&
          ` It has named none yet for ${people(unknown)}: a rule for a group looks at them when they next sign in, or within minutes if this server can ask about them.`}
      </p>
    </section>
  );
}
