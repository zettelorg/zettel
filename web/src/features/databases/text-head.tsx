import { Link } from "@tanstack/react-router";
import { Ellipsis, Maximize2, Pencil, Users } from "lucide-react";
import { useState } from "react";

import type { PageNode, View } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { asPageTitle, PAGE_TITLE_MAX } from "@/api/single-line";
import { PageGlyph, pageRef, useTreeActions } from "@/features/tree";
import { Button, IconButton, Menu, MenuItem } from "@/ui";

import type { InText } from "./context";
import { NameDialog } from "./dialogs";

export interface TextHeadProps {
  node: PageNode;
  /** Whether the reader may change the database, and so its name. */
  editable: boolean;
  /** The view that is open there. */
  view: View;
  inText: InText;
}

/** What a database in a text is called, as a link to its page, and what can be done with its place there. */
export function TextHead({ node, editable, view, inText }: TextHeadProps) {
  const { slug } = useWorkspace();
  const { rename } = useTreeActions();
  const [naming, setNaming] = useState(false);
  const { onViewForAll, onAll } = inText;
  const isNameless = node.title === "";
  return (
    <div className="flex min-w-0 items-center gap-1 pb-1">
      <Link
        to="/w/$slug/p/$pageRef"
        params={{ slug, pageRef: pageRef(node) }}
        className="flex min-w-0 items-center gap-2 rounded-sm px-1 font-semibold hover:bg-hover"
      >
        <PageGlyph icon={node.icon} kind={node.kind} />
        <bdi className="truncate">{isNameless ? "Untitled" : node.title}</bdi>
      </Link>
      {isNameless && editable && (
        <Button size="sm" variant="ghost" onClick={() => setNaming(true)}>
          Name it
        </Button>
      )}
      <Menu
        trigger={
          <IconButton
            icon={Ellipsis}
            size="sm"
            label={`Actions for ${isNameless ? "this database" : node.title}`}
          />
        }
      >
        <MenuItem icon={Maximize2} onClick={onAll}>
          Open as page
        </MenuItem>
        {editable && (
          <MenuItem icon={Pencil} onClick={() => setNaming(true)}>
            Rename…
          </MenuItem>
        )}
        {onViewForAll !== null && view.id !== inText.view && (
          <MenuItem icon={Users} onClick={() => onViewForAll(view.id)}>
            Show “{view.name}” here to everybody
          </MenuItem>
        )}
      </Menu>
      {naming && (
        <NameDialog
          title="Rename the database"
          label="Name of the database"
          name={node.title}
          max={PAGE_TITLE_MAX}
          onSave={(name) =>
            rename.mutateAsync({ page: node.id, title: asPageTitle(name), known: [node.title] })
          }
          onClose={() => setNaming(false)}
        />
      )}
    </div>
  );
}
