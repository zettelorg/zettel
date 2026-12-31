import { Ellipsis, Plus } from "lucide-react";

import { makesSpaces, spaceMeans, whoMakesSpaces } from "@/api/spaces";
import { useWorkspace } from "@/app/session";
import { newSpace } from "@/lib/new-space";
import { Button, Icon, IconButton, Popover, PopoverClose } from "@/ui";

/**
 * Behind the heading "Spaces": what a space is, and the way to another one or to whoever makes them. It is no menu: words in
 * a menu are not read out, and for most people there is nothing here to choose.
 */
export function SpacesMenu() {
  const { id, name, role } = useWorkspace();
  return (
    <Popover
      align="end"
      aria-label="About spaces"
      className="grid max-w-64 gap-2 text-sm text-pretty wrap-anywhere"
      trigger={
        <IconButton icon={Ellipsis} label="About spaces" size="sm" className="text-ink-faint" />
      }
    >
      <p>{spaceMeans(name)}</p>
      {makesSpaces[role] ? (
        <PopoverClose onClick={() => newSpace.ask(id)}>
          <Button size="sm" iconStart={<Icon icon={Plus} />}>
            New space…
          </Button>
        </PopoverClose>
      ) : (
        <p>{whoMakesSpaces(name)}</p>
      )}
    </Popover>
  );
}
