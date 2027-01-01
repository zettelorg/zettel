import { useRef, useState } from "react";

import { errorMessage } from "@/api/errors";
import { holdsSeveral } from "@/api/values";
import { showToast } from "@/ui";

import type { Editing } from "./editing";
import { type Choosable, chosenIn, valueOf } from "./sources";
import { useGone } from "./use-gone";

type Around = Pick<
  Editing,
  "property" | "value" | "label" | "now" | "wish" | "onSave" | "onGone" | "onEnd"
>;

/**
 * What is chosen in the list of a cell. Something that has to be made first can be long in coming, and the person goes on
 * meanwhile: **it comes to what is chosen by then**, here or in another list of the cell, and takes nothing away. Where there is room
 * for one thing only, the last wish counts.
 */
export function useChoosing({
  property: { kind },
  value,
  label,
  now,
  wish,
  onSave,
  onGone,
  onEnd,
}: Around) {
  const [chosen, show] = useState(() => chosenIn(value));
  /** The same, for an answer that comes to an older picture. */
  const latest = useRef(chosen);
  const [making, setMaking] = useState<readonly string[]>([]);
  const [failed, setFailed] = useState<unknown>(null);
  const isHere = useGone(onGone);
  const isSeveral = holdsSeveral[kind];

  const put = (next: readonly Choosable[]) => {
    latest.current = [...next];
    show([...next]);
    onSave(valueOf(kind, next, value));
    if (!isSeveral) onEnd("stay");
  };
  const choose = (item: Choosable) => {
    const others = latest.current.filter(({ id }) => id !== item.id);
    const isIn = others.length < latest.current.length;
    const rest = isSeveral ? others : [];
    put(isIn ? rest : [...rest, item]);
  };
  /** Something is there that was made for this cell. */
  const add = (item: Choosable, isWanted: () => boolean) => {
    if (!isSeveral) {
      if (!isWanted()) return;
      if (isHere.current) put([item]);
      // An option that was long in the making is chosen all the same, and closes nothing that was opened since.
      else onSave(valueOf(kind, [item], value));
      return;
    }
    const base = isHere.current ? null : now();
    const there = isHere.current ? latest.current : chosenIn(base);
    if (there.some(({ id }) => id === item.id)) return;
    if (isHere.current) put([...there, item]);
    else onSave(valueOf(kind, [...there, item], base), base);
  };
  /** Makes one under a name and chooses it. Once, however often the person asks. */
  const make = (name: string, maker: (name: string) => Promise<Choosable>, done: () => void) => {
    if (making.includes(name)) return;
    const isWanted = wish();
    setFailed(null);
    setMaking((all) => [...all, name]);
    maker(name)
      .then(
        (item) => {
          done();
          add(item, isWanted);
        },
        (error: unknown) => {
          setFailed(error);
          if (isHere.current) return;
          showToast({
            title: `“${name}” was not put into ${label}`,
            description: errorMessage(error),
            tone: "danger",
            timeout: 0,
          });
        },
      )
      .finally(() => setMaking((all) => all.filter((one) => one !== name)));
  };
  return { chosen, choose, make, failed, hush: () => setFailed(null) };
}
