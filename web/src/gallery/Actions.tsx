import { ArrowRight, Bold, MessageSquare, MoreHorizontal, Plus, Star, Trash2 } from "lucide-react";
import { useState } from "react";

import { Button, Icon, IconButton, Kbd, Spinner, Tooltip, type ButtonVariant } from "../ui";
import { galleryParam, Specimen, Stack, State } from "./parts";

const variants: readonly ButtonVariant[] = ["primary", "outline", "soft", "ghost", "danger"];

export function Actions() {
  const [bold, setBold] = useState(true);
  return (
    <Stack>
      <Specimen title="Button" note="Five variants. Outline is the default; one primary per view.">
        {variants.map((variant) => (
          <Button key={variant} variant={variant}>
            {variant}
          </Button>
        ))}
      </Specimen>
      <Specimen title="Button sizes and icons">
        <Button size="sm">Small</Button>
        <Button size="md">Medium</Button>
        <Button size="lg">Large</Button>
        <Button variant="primary" iconStart={<Icon icon={Plus} />}>
          New page
        </Button>
        <Button iconEnd={<Icon icon={ArrowRight} />}>Continue</Button>
      </Specimen>
      <Specimen title="Button states" note="A loading button keeps its place in the tab order.">
        {variants.map((variant) => (
          <Button key={variant} variant={variant} disabled>
            Disabled
          </Button>
        ))}
        <Button variant="primary" loading>
          Saving
        </Button>
        <Button loading>Saving</Button>
      </Specimen>
      <Specimen title="IconButton" note="Always named. The small size keeps a full-size target.">
        <State label="ghost">
          <IconButton icon={MoreHorizontal} label="More" />
        </State>
        <State label="outline">
          <IconButton icon={Star} label="Favourite" variant="outline" />
        </State>
        <State label="soft">
          <IconButton icon={MessageSquare} label="Comments" variant="soft" />
        </State>
        <State label="small">
          <IconButton icon={Plus} label="Add" size="sm" />
        </State>
        <State label={bold ? "pressed" : "not pressed"}>
          <IconButton icon={Bold} label="Bold" pressed={bold} onClick={() => setBold(!bold)} />
        </State>
        <State label="disabled">
          <IconButton icon={Trash2} label="Delete" disabled />
        </State>
      </Specimen>
      <Specimen title="Tooltip" note="On hover and on keyboard focus. Escape hides it.">
        <Tooltip content="Favourite" defaultOpen={galleryParam("open") === "tooltip"}>
          <IconButton icon={Star} label="Favourite" variant="outline" />
        </Tooltip>
        <Tooltip content="Search" shortcut="Ctrl K" side="right">
          <Button>With a shortcut</Button>
        </Tooltip>
      </Specimen>
      <Specimen title="Kbd">
        <Kbd>Ctrl K</Kbd>
        <Kbd>Esc</Kbd>
        <Kbd>↵</Kbd>
        <span className="text-sm text-ink-muted">
          Press <Kbd>/</Kbd> for blocks
        </span>
      </Specimen>
      <Specimen title="Spinner">
        <Spinner size="sm" />
        <Spinner />
        <Spinner size="lg" />
        <span className="inline-flex items-center gap-2 text-sm text-ink-muted">
          <Spinner label={null} /> Importing 214 pages
        </span>
      </Specimen>
    </Stack>
  );
}
