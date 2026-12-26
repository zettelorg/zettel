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
  Select,
  showToast,
  TextField,
  Tooltip,
} from "../ui";
import { galleryParam, Specimen, Stack } from "./parts";

const spaces: readonly { name: string; icon: LucideIcon }[] = [
  { name: "Engineering", icon: FolderInput },
  { name: "Operations", icon: FolderInput },
  { name: "Handbook", icon: FolderInput },
];

const longTitle =
  "Save acknowledgements, close codes and what the client does when the socket never answers";

const expiries = [
  { value: "week", label: "In a week" },
  { value: "month", label: "In a month" },
  { value: "never", label: "Never" },
] as const;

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
          onConfirm={() => {
            showToast({ title: "3 pages moved to Trash", tone: "success" });
          }}
          trigger={<Button variant="danger">Delete pages</Button>}
        />
      </Specimen>
      <Specimen
        title="AlertDialog with an action that takes time"
        note="Busy while the promise is pending. A failure is shown in the dialog; after eight seconds the user may leave."
      >
        <AlertDialog
          title="Leave Fernhill?"
          description="You lose access to its pages until someone invites you again."
          confirmLabel="Leave workspace"
          onConfirm={() => new Promise((resolve) => setTimeout(resolve, 1500))}
          trigger={<Button>Succeeds after a moment</Button>}
        />
        <AlertDialog
          title="Leave Fernhill?"
          description="You lose access to its pages until someone invites you again."
          confirmLabel="Leave workspace"
          failureMessage={() => "You are the last owner. Make someone else an owner first."}
          onConfirm={() => new Promise((_resolve, reject) => setTimeout(reject, 800))}
          trigger={<Button>Fails</Button>}
        />
        <AlertDialog
          title="Leave Fernhill?"
          description="You lose access to its pages until someone invites you again."
          confirmLabel="Leave workspace"
          onConfirm={() => new Promise(() => undefined)}
          trigger={<Button>Never answers</Button>}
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
        title="Layers"
        note="Whatever opens last is on top: a dialog opened from a popover covers it."
      >
        <Popover
          title="Public link"
          defaultOpen={open === "layers"}
          trigger={<Button>Popover with a dialog</Button>}
        >
          <p className="text-ink-muted">Anyone with the link can read this page.</p>
          <div className="mt-3">
            <Dialog
              title="Set an expiry"
              description="The link stops working after this date."
              defaultOpen={open === "layers"}
              trigger={<Button size="sm">Set an expiry</Button>}
            >
              <Select label="Expires" options={expiries} defaultValue="month" />
            </Dialog>
          </div>
        </Popover>
      </Specimen>
      <Specimen title="Long titles" note="A popup is never wider than the room it has.">
        <Menu defaultOpen={open === "long"} trigger={<Button>Recent pages</Button>}>
          <MenuItem icon={Pencil} shortcut="Ctrl R">
            {longTitle}
          </MenuItem>
          <MenuItem icon={Copy}>Close codes</MenuItem>
        </Menu>
        <Select
          label="Parent page"
          hideLabel
          options={[
            { value: "long", label: longTitle },
            { value: "short", label: "Close codes" },
          ]}
          defaultValue="long"
          defaultOpen={open === "long-select"}
          className="w-40"
        />
        <Tooltip content={longTitle} defaultOpen={open === "long-tooltip"} side="top">
          <Button>A long tooltip</Button>
        </Tooltip>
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
