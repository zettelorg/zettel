import { useRouter } from "@tanstack/react-router";
import type { ReactNode } from "react";

import type { PageId, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { DatabaseView } from "@/features/databases";
import { pageRef } from "@/features/tree";

import { Peek } from "./peek";

export interface DatabasePageProps {
  node: PageNode;
  editable: boolean;
  /** The panel beside the screen has room for one thing: whatever else is in it makes way for a row. */
  onBeside: () => void;
  /** Whether something else has taken that room since. */
  isTaken: boolean;
}

/** The rows of a database on its page, with the one that is opened beside them. */
export function DatabasePage({ node, editable, onBeside, isTaken }: DatabasePageProps): ReactNode {
  const router = useRouter();
  const { slug } = useWorkspace();
  const onWhole = (id: PageId) =>
    void router.navigate({
      to: "/w/$slug/p/$pageRef",
      params: { slug, pageRef: pageRef({ id, title: "" }) },
    });
  return (
    <DatabaseView
      node={node}
      editable={editable}
      onWhole={onWhole}
      beside={{
        onBeside,
        peek: (row, onClose, menu) =>
          isTaken ? null : <Peek row={row} onClose={onClose} menu={menu} />,
      }}
    />
  );
}
