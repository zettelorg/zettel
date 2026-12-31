import type { Editor } from "@tiptap/core";
import { useEffect } from "react";

import { showToast } from "@/ui";

import { useStore } from "../store";
import { lookAgain } from "../suggest/suggest";
import type { HelpDesk } from "./desk";
import type { LazyHelp } from "./lazy";

interface HelpShownProps {
  editor: Editor;
  desk: HelpDesk;
  lazy: LazyHelp;
}

/** The card with help, once somebody has asked for it and what draws it is here. */
export function HelpShown({ editor, desk, lazy }: HelpShownProps) {
  const open = useStore(desk.open);
  const fetched = useStore(lazy.state);
  const isLost = open !== null && fetched.is === "failed";
  // The menu of blocks asks whether there is help when it opens, and the answer comes a moment later.
  useEffect(() => desk.help.subscribe(() => lookAgain(editor)), [desk, editor]);
  useEffect(() => {
    if (open !== null) lazy.demand();
  }, [open, lazy]);
  useEffect(() => {
    if (!isLost) return;
    desk.open.set(null);
    showToast({
      title: "Help with the text could not be loaded",
      description: "Try again in a moment.",
      tone: "danger",
    });
  }, [isLost, desk]);
  if (open === null || fetched.is !== "here") return null;
  const { HelpCard } = fetched.parts;
  return <HelpCard key={open.number} editor={editor} desk={desk} press={open} />;
}
