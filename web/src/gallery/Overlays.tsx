import {
  Copy,
  FolderInput,
  Link2,
  MoreHorizontal,
  Pencil,
  Star,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";

import {
  AlertDialog,
  Button,
  ContextMenu,
  Dialog,
  DialogClose,
  IconButton,
  Menu,
  MenuCheckboxItem,
  MenuGroup,
  MenuItem,
  MenuSeparator,
  MenuSub,
  Popover,
  PopoverClose,
  showToast,
  TextField,
} from "../ui";
import { galleryParam, Specimen, Stack } from "./parts";

const spaces: readonly { name: string; icon: LucideIcon }[] = [
  { name: "Engineering", icon: FolderInput },
  { name: "Operations", icon: FolderInput },
  { name: "Handbook", icon: FolderInput },
];

function PageMenuItems() {
  const [wide, setWide] = useState(false);
  return (
    <>
      <MenuItem icon={Pencil} shortcut="F2">
        Rename
      </MenuItem>
      <MenuItem icon={Copy} shortcut="Ctrl D">
        Duplicate
      </MenuItem>
      <MenuItem icon={Star}>Add to favourites</MenuItem>
      <MenuSub label="Move to" icon={FolderInput}>
        {spaces.map((space) => (
          <MenuItem key={space.name} icon={space.icon}>
            {space.name}
          </MenuItem>
        ))}
      </MenuSub>
      <MenuItem icon={Link2} disabled>
        Copy link
      </MenuItem>
      <MenuSeparator />
      <MenuGroup label="View">
        <MenuCheckboxItem checked={wide} onCheckedChange={setWide}>
          Full width
        </MenuCheckboxItem>
      </MenuGroup>
      <MenuSeparator />
      <MenuItem icon={Trash2} tone="danger" shortcut="Del">
        Move to Trash
      </MenuItem>
    </>
  );
}

export function Overlays() {
  const open = galleryParam("open");
  return (
    <Stack>
      <Specimen
        title="Dialog"
        note="Focus stays inside. Escape, the close button and a click outside dismiss it."
      >
        <Dialog
          title="Rename workspace"
          description="Members see the new name at once."
          defaultOpen={open === "dialog"}
          trigger={<Button>Open dialog</Button>}
          footer={
            <>
              <DialogClose>
                <Button>Cancel</Button>
              </DialogClose>
              <DialogClose>
                <Button variant="primary">Rename</Button>
              </DialogClose>
            </>
          }
        >
          <TextField label="Name" defaultValue="Fernhill" />
        </Dialog>
      </Specimen>
      <Specimen
        title="AlertDialog"
        note="A click outside does not dismiss it, and focus starts on Cancel."
      >
        <AlertDialog
          title="Delete 3 pages?"
          description="They move to Trash and are removed for good after 30 days."
          confirmLabel="Delete"
          tone="danger"
          defaultOpen={open === "alert"}
          onConfirm={() => showToast({ title: "3 pages moved to Trash", tone: "success" })}
          trigger={<Button variant="danger">Delete pages</Button>}
        />
      </Specimen>
      <Specimen title="Popover">
        <Popover
          title="Public link"
          defaultOpen={open === "popover"}
          trigger={<Button>Share settings</Button>}
        >
          <p className="text-ink-muted">Anyone with the link can read this page until 31 Jan.</p>
          <div className="mt-3 flex justify-end">
            <PopoverClose>
              <Button size="sm">Done</Button>
            </PopoverClose>
          </div>
        </Popover>
      </Specimen>
      <Specimen
        title="Menu"
        note="Arrow keys move, a letter jumps to an item, the right arrow opens a submenu."
      >
        <Menu defaultOpen={open === "menu"} trigger={<Button>Page actions</Button>}>
          <PageMenuItems />
        </Menu>
        <Menu align="end" trigger={<IconButton icon={MoreHorizontal} label="More actions" />}>
          <PageMenuItems />
        </Menu>
      </Specimen>
      <Specimen title="ContextMenu" note="Right click, Shift+F10, or a long press.">
        <ContextMenu
          menu={<PageMenuItems />}
          className="grid h-24 w-full max-w-sm place-items-center rounded-md bg-sunken text-sm text-ink-muted"
        >
          Right click here
        </ContextMenu>
      </Specimen>
      <Specimen
        title="Toast"
        note="F6 moves focus to the toasts. A danger toast interrupts a screen reader."
      >
        <Button onClick={() => showToast({ title: "Link copied" })}>Neutral</Button>
        <Button
          onClick={() =>
            showToast({
              title: "Page moved to Trash",
              tone: "success",
              action: { label: "Undo", onClick: () => showToast({ title: "Page restored" }) },
            })
          }
        >
          Success with undo
        </Button>
        <Button
          onClick={() =>
            showToast({
              title: "Could not save",
              description: "The server did not answer. Your edits are kept in this tab.",
              tone: "danger",
              timeout: 0,
            })
          }
        >
          Danger, stays
        </Button>
      </Specimen>
    </Stack>
  );
}
