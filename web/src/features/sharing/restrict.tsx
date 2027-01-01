import { Lock } from "lucide-react";
import { useEffect, useId, useRef, useState, type SyntheticEvent } from "react";

import { messageAt } from "@/api/form-problem";
import { unknownOutcome } from "@/api/outcome";
import type { PageId, PublicConsent, RestrictKeep } from "@/api/types";
import { Confirm, problemIn } from "@/features/settings";
import { asksToPublish, belowPage, PublicConfirm } from "@/features/tree";
import { Button, FormError, Icon, Switch } from "@/ui";

import { focusStill } from "@/lib/focus";
import {
  modeRefusals,
  useInherit,
  useParentId,
  useParentName,
  useRestrict,
} from "./use-page-sharing";

/** Who keeps access when a page stops inheriting, and what that means for everybody else. */
const keeping: Record<RestrictKeep, { label: string; means: string }> = {
  only_me: {
    label: "Only me",
    means:
      "Everybody else loses access as soon as you confirm, including people added on this page. Guest invites to it that are still open are cancelled. Pages under this one that are shared separately keep only the people added there.",
  },
  current_people: {
    label: "Keep the people who have access now",
    means:
      "Nobody loses access now. Everyone who can open this page keeps the level they have, but later changes to the place it is in no longer reach it.",
  },
};

const order = ["only_me", "current_people"] as const satisfies RestrictKeep[];

interface ChoiceProps {
  page: PageId;
  onDone: () => void;
}

/** The question behind the switch. Nothing changes before "Restrict page". */
function KeepChoice({ page, onDone }: ChoiceProps) {
  const name = useId();
  const [keep, setKeep] = useState<RestrictKeep | null>(null);
  const restrict = useRestrict(page);
  const first = useRef<HTMLInputElement>(null);
  // The switch that opened this is where focus was. The question is what comes next.
  useEffect(() => focusStill(first.current), []);
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (keep !== null && !restrict.isPending) restrict.mutate(keep, { onSuccess: onDone });
  };
  return (
    <form
      noValidate
      onSubmit={submit}
      className="mt-3 flex flex-col gap-3 rounded-md bg-sunken p-3"
    >
      <fieldset className="flex flex-col gap-2.5" disabled={restrict.isPending}>
        <legend className="mb-2 text-sm font-medium text-ink">
          Who keeps access when this page stops inheriting?
        </legend>
        {order.map((value, index) => (
          <label key={value} className="flex items-start gap-2.5 text-sm text-ink">
            <input
              ref={index === 0 ? first : undefined}
              type="radio"
              name={name}
              className="mt-0.5 size-4 shrink-0 accent-accent"
              checked={keep === value}
              onChange={() => setKeep(value)}
              // The label holds both lines, and would read the second as part of the name.
              aria-labelledby={`${name}-${value}-label`}
              aria-describedby={`${name}-${value}-means`}
            />
            <span className="min-w-0">
              <span id={`${name}-${value}-label`} className="block font-medium">
                {keeping[value].label}
              </span>
              <span
                id={`${name}-${value}-means`}
                className="block text-xs text-pretty text-ink-muted"
              >
                {keeping[value].means}
              </span>
            </span>
          </label>
        ))}
      </fieldset>
      <FormError>
        {unknownOutcome(restrict.error) ??
          messageAt(problemIn(restrict.error, { inputs: {} }, modeRefusals), "form")}
      </FormError>
      <div className="flex flex-wrap justify-end gap-2">
        <Button onClick={onDone} disabled={restrict.isPending}>
          Cancel
        </Button>
        <Button
          type="submit"
          variant="primary"
          loading={restrict.isPending}
          disabled={keep === null}
        >
          Restrict page
        </Button>
      </div>
    </form>
  );
}

interface StopProps {
  page: PageId;
  /** How the page is called in a sentence: `“Plan”`, or "this untitled page". */
  named: string;
  /** What the page is in, as it reads in a sentence: `the space “General”`. */
  parent: string;
  /** The server wants a yes to something else first: that a public link will show the page. */
  onAsked: () => void;
  onClose: () => void;
}

/** Before the page's own list is dropped: who gets access back, and who loses it. */
function StopRestricting({ page, named, parent, onAsked, onClose }: StopProps) {
  const inherit = useInherit(page);
  const confirmed = async (consent: PublicConsent) => {
    try {
      await inherit.confirmed(consent);
    } catch (error) {
      if (!asksToPublish(error)) throw error;
      onAsked();
    }
  };
  return (
    <Confirm
      tone="danger"
      title={`Stop restricting ${named}?`}
      description={`Everyone with access to ${parent} will be able to open this page again, with the level they have there. The list of this page is dropped: whoever is on it keeps access only if they can open ${parent}. That goes for you too.`}
      confirmLabel="Stop restricting"
      change={{ confirmed, explain: inherit.explain }}
      input="ask"
      onClose={onClose}
    />
  );
}

/**
 * The second question, where the place of the page is public: once it is no longer restricted,
 * anybody with that link reads it. Only a person can say yes to that.
 */
function PublishByInheriting({ page, named, onClose }: Omit<StopProps, "parent" | "onAsked">) {
  const inherit = useInherit(page);
  const below = useParentId(page, true);
  return (
    <PublicConfirm
      action="inherit"
      named={named}
      place={belowPage(below)}
      onConfirm={() => inherit.confirmed("accept")}
      onClose={onClose}
    />
  );
}

export interface RestrictSectionProps {
  page: PageId;
  /** How the page is called in a sentence: `“Plan”`, or "this untitled page". */
  named: string;
  restricted: boolean;
  /** Whether the question is open. Its owner holds it, so that a refusal elsewhere can open it. */
  choosing: boolean;
  onChoosing: (choosing: boolean) => void;
}

/**
 * The switch that takes a page out of what it inherits, and puts it back. It shows what the
 * server says: turning it on asks who keeps access first, and turning it off asks before anybody
 * gets access back.
 */
export function RestrictSection({
  page,
  named,
  restricted,
  choosing,
  onChoosing,
}: RestrictSectionProps) {
  // No question, the one before the list is dropped, or the one before the page becomes public.
  const [stopping, setStopping] = useState<"no" | "ask" | "public">("no");
  // Asked for while the switch is on, so that the question has the name when it opens.
  const parent = useParentName(page, restricted);
  return (
    <section className="flex flex-col">
      <div className="flex items-start gap-2.5">
        <Icon icon={Lock} className="mt-0.5 text-ink-muted" />
        <Switch
          className="min-w-0 flex-1"
          label="Restrict this page"
          description={
            restricted
              ? "Only the people in the list below can open it."
              : "Stop inheriting, so that only people you keep or add here can open it."
          }
          checked={restricted}
          onCheckedChange={(on) => {
            if (on) onChoosing(true);
            else setStopping("ask");
          }}
        />
      </div>
      {choosing && !restricted && <KeepChoice page={page} onDone={() => onChoosing(false)} />}
      {stopping === "ask" && (
        <StopRestricting
          page={page}
          named={named}
          parent={parent}
          onAsked={() => setStopping("public")}
          // It closes itself only: the question that it brought stays.
          onClose={() => setStopping((now) => (now === "ask" ? "no" : now))}
        />
      )}
      {stopping === "public" && (
        <PublishByInheriting page={page} named={named} onClose={() => setStopping("no")} />
      )}
    </section>
  );
}
