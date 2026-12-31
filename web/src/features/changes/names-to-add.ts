import { useEffect } from "react";

import { onErase } from "@/lib/erasers";
import { changeKeptForm, useFormDraft, type KeptFields } from "@/lib/form-draft";

const linesOf = (text: string): string[] => text.split("\n").filter((line) => line !== "");

/** What became of a name that was sent. */
export type Added = "added" | "not_added";

export interface NamesToAdd {
  /** What the field holds. */
  typed: string;
  type: (text: string) => void;
  /** The name goes to the server, and the field is free for the next one. */
  sent: (name: string) => void;
  /** The server has answered, or nobody has: a name that was not added comes back to the field. */
  ended: (name: string, how: Added) => void;
}

/** What is kept of such a field. */
interface Names {
  /** What is in the field. */
  name: string;
  /** Those that were sent and are not known to be stored, one on each line. */
  sent: string;
}

type Step = (now: Names) => Partial<Names>;

/**
 * The names that this tab has on their way, by the field that they are of. The field can be closed
 * and opened again meanwhile, and still knows then which ones to wait for. After a reload there are
 * none, and nothing is known of any name that was sent before.
 */
const flying = new Map<string, Set<string>>();

/** The fields that are on the screen, each with the way to change what it holds. */
const shown = new Map<string, (step: Step) => void>();

const isFlying = (about: string, name: string): boolean => flying.get(about)?.has(name) ?? false;

/** `name` in the field, or, when that is free, the first of `sent` that nobody waits for any more. */
function filled(about: string, name: string, sent: readonly string[]): Names {
  const next = name === "" ? sent.find((one) => !isFlying(about, one)) : undefined;
  return { name: next ?? name, sent: sent.filter((one) => one !== next).join("\n") };
}

const begin =
  (about: string) =>
  (kept: KeptFields): Names =>
    filled(about, kept.text("name", ""), linesOf(kept.text("sent", "")));

/** What becomes of the names of a field once `name` was added, or was not. */
const endOf =
  (about: string, name: string, how: Added): Step =>
  (now) => {
    const others = linesOf(now.sent).filter((one) => one !== name);
    // It may be in the field again, for whoever has sent it a second time.
    const typed = now.name === name ? "" : now.name;
    return how === "added" ? filled(about, typed, others) : filled(about, typed, [name, ...others]);
  };

/**
 * The names that somebody types one after the other into one field, each of which is sent by itself.
 * The field is empty as soon as a name is sent, but the name stays kept in this browser until the
 * server has it: a reload in between, or a refusal, gives it back. When the next one is being typed
 * already, it waits, and comes when the field is free.
 *
 * An answer changes the field that is on the screen by then, or, if there is none, what is kept: never
 * what a field held that has gone.
 */
export function useNamesToAdd(about: string): NamesToAdd {
  const { fields, change, changeFrom } = useFormDraft(about, begin(about));
  useEffect(() => {
    shown.set(about, changeFrom);
    return () => {
      if (shown.get(about) === changeFrom) shown.delete(about);
    };
  });
  return {
    typed: fields.name,
    type: (name) => change({ name }),
    sent: (name) => {
      flying.set(about, new Set(flying.get(about)).add(name));
      onErase(forgetAll);
      changeFrom((now) => {
        const others = linesOf(now.sent).filter((one) => one !== name);
        return filled(about, "", [...others, name]);
      });
    },
    ended: (name, how) => {
      flying.get(about)?.delete(name);
      const step = endOf(about, name, how);
      const field = shown.get(about);
      if (field === undefined) changeKeptForm(about, begin(about), step);
      else field(step);
    },
  };
}

function forgetAll(): void {
  flying.clear();
}
