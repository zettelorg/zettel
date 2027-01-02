import { SmilePlus } from "lucide-react";
import { type ComponentProps, useState } from "react";

import type { PageNode } from "@/api/types";
import { useTreeActions } from "@/features/tree";
import { later } from "@/lib/later";
import { Button, Icon, Lost, Popover, Spinner } from "@/ui";

// The picker and its emoji are fetched when somebody first points at the icon.
const picker = () => import("./icon-picker");
const usePicker = later(picker);

type Picker = Awaited<ReturnType<typeof picker>>["IconPicker"];

function IconPicker(props: ComponentProps<Picker>) {
  const code = usePicker();
  if (code.is === "here") return <code.parts.IconPicker {...props} />;
  return code.is === "lost" ? (
    <Lost code={code}>The icons could not be loaded.</Lost>
  ) : (
    <div className="grid h-[22rem] w-63 place-items-center">
      <Spinner label="Loading the icons" />
    </div>
  );
}

function prepare(): void {
  void picker()
    .then(({ prepareEmoji }) => prepareEmoji())
    .catch(() => undefined);
}

/** The emoji of a page at the size of its title. */
const glyph = "grid size-11 place-items-center rounded-md text-[2rem] leading-none";

export interface PageIconProps {
  node: Pick<PageNode, "id" | "icon">;
  /** Whether the reader may change the icon. */
  editable: boolean;
}

/**
 * The icon of a page, above its title. Who may change the page gets a button in its place, also
 * when there is none yet, that opens a picker. A new icon is shown at once and taken back if the
 * server refuses it, as the tree does with every change.
 */
export function PageIcon({ node, editable }: PageIconProps) {
  const { setIcon, clearIcon } = useTreeActions();
  const [open, setOpen] = useState(false);
  const { id: page, icon } = node;

  if (!editable) {
    return icon === null ? null : <div className={`${glyph} mb-3 -ml-1.5`}>{icon}</div>;
  }
  // Pointing at the button is the moment to fetch what it opens.
  const early = { onPointerEnter: prepare, onFocus: prepare, onTouchStart: prepare };
  const trigger =
    icon === null ? (
      <Button variant="ghost" iconStart={<Icon icon={SmilePlus} />} {...early}>
        Add icon
      </Button>
    ) : (
      <button
        type="button"
        aria-label={`Change icon, ${icon}`}
        className={`${glyph} hover:bg-hover`}
        {...early}
      >
        {icon}
      </button>
    );
  return (
    <div className={icon === null ? "mb-2 -ml-2.5 flex" : "mb-3 -ml-1.5 flex"}>
      <Popover aria-label="Choose an icon" open={open} onOpenChange={setOpen} trigger={trigger}>
        <IconPicker
          onPick={(emoji) => {
            setIcon.mutate({ page, icon: emoji });
            setOpen(false);
          }}
          onRemove={
            icon === null
              ? null
              : () => {
                  clearIcon.mutate({ page });
                  setOpen(false);
                }
          }
        />
      </Popover>
    </div>
  );
}
