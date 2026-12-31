import { Ellipsis, Plus } from "lucide-react";

import { makesSpaces, spaceMeans, whoMakesSpaces } from "@/api/spaces";
import { useWorkspace } from "@/app/session";
import { newSpace } from "@/lib/new-space";
import { IconButton, Menu, MenuItem, MenuNote, MenuSeparator } from "@/ui";

/** Words in a menu, in as many lines as they need: a menu is no wider for them. */
export function MenuWords({ children }: { children: string }) {
  return (
    <MenuNote>
      <span className="block max-w-56 text-pretty whitespace-normal">{children}</span>
    </MenuNote>
  );
}

/** The menu of the heading "Spaces": what a space is, and the way to another one or to whoever makes them. */
export function SpacesMenu() {
  const workspace = useWorkspace();
  return (
    <Menu
      align="end"
      trigger={
        <IconButton icon={Ellipsis} label="About spaces" size="sm" className="text-ink-faint" />
      }
    >
      <MenuWords>{spaceMeans(workspace.name)}</MenuWords>
      <MenuSeparator />
      {makesSpaces[workspace.role] ? (
        <MenuItem icon={Plus} onClick={newSpace.ask}>
          New space…
        </MenuItem>
      ) : (
        <MenuWords>{whoMakesSpaces(workspace.name)}</MenuWords>
      )}
    </Menu>
  );
}
