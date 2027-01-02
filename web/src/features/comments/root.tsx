import "./comments.css";

import { useEffect, useMemo } from "react";
import { flushSync } from "react-dom";

import { PanelSlot } from "@/app/panel-slot";
import { useMe, useWorkspace } from "@/app/session";
import { loadCommentField } from "@/editor";
import { atLeastLevel } from "@/features/sharing";
import { copyPageLink, threadHash } from "@/features/tree";
import { showToast, VisuallyHidden } from "@/ui";

import { useBegun } from "./begun";
import { DeskOf, useDeskOf } from "./desk";
import type { PageCommentsProps } from "./entry";
import { useNews, useSaid } from "./news";
import { OnPage } from "./on-page";
import { Panel } from "./panel";
import { useWhere } from "./queries";
import type { Who } from "./reader";

export interface CommentsRootProps extends PageCommentsProps {
  /** The line under the title was pressed before this code was there. */
  writesAtOnce: boolean;
}

/**
 * The comments of a page, once they are needed: the threads under its title, the panel with all of
 * them, every change to them, and the one region that tells a screen reader what happened.
 */
export function CommentsRoot({ node, pages, trashed, comments, writesAtOnce }: CommentsRootProps) {
  const me = useMe();
  const { slug } = useWorkspace();
  const { panel, show, made, goOn, talk } = comments;
  const where = useWhere(node.id);
  const [said, announce] = useSaid();
  const desk = useDeskOf(where, announce);
  const begun = useBegun(panel, where.page_id, desk);
  useNews(where, me.user_id, announce);
  const who = useMemo<Who>(
    () => ({
      writes: !trashed && atLeastLevel(node.level, "comment"),
      rules: !trashed && atLeastLevel(node.level, "full"),
      me: { id: me.user_id, name: me.display_name },
      pages,
      copyLink: (thread) => void copyPageLink(slug, node, threadHash(thread)),
      goToWords: trashed
        ? null
        : (thread) => {
            // Its words stand out in the text while it is the one that is read. The text has to know that before it
            // goes there: whoever only reads has the focus on those words, and the button that they pressed goes.
            flushSync(() => show({ is: "one", thread, focus: "text" }));
            if (talk.text?.show(thread) !== true) {
              showToast({ title: "These words are not on the page now" });
            }
          },
    }),
    [trashed, node, me.user_id, me.display_name, pages, slug, show, talk],
  );
  // Whoever may answer has the field before the first key, not after it.
  useEffect(() => {
    if (who.writes) loadCommentField();
  }, [who.writes]);
  return (
    <DeskOf value={desk}>
      {/* There from the start, so that what is put into it later is read out. */}
      <VisuallyHidden>
        <span role="status">{said}</span>
      </VisuallyHidden>
      <OnPage
        who={who}
        frozen={trashed}
        writesAtOnce={writesAtOnce}
        begun={begun}
        isWritten={panel.is === "words"}
        onGoOn={goOn}
      />
      {panel.is !== "closed" && (
        <PanelSlot label="Comments" asked={panel}>
          <Panel
            view={panel}
            who={who}
            frozen={trashed}
            talk={talk}
            begun={begun}
            onShow={show}
            onMade={made}
          />
        </PanelSlot>
      )}
    </DeskOf>
  );
}
