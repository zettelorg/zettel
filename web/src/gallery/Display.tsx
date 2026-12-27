import { FileText, Inbox, LayoutGrid, Table2 } from "lucide-react";

import {
  Avatar,
  AvatarGroup,
  Badge,
  Button,
  EmptyState,
  Icon,
  Skeleton,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  Tag,
  tagColors,
  VisuallyHidden,
  type IconSize,
} from "../ui";
import { AppIcon } from "../lib/app-icon/AppIcon";
import { Specimen, Stack, State } from "./parts";

const people = [
  { name: "Tobin Reyes", tone: "cursor-1" },
  { name: "Ines Varga", tone: "cursor-2" },
  { name: "Mara Kessler", tone: "ink" },
  { name: "Juno Park" },
  { name: "Lev Aron" },
] as const;

const iconSizes: readonly IconSize[] = ["xs", "sm", "md", "lg", "xl"];

export function Display() {
  return (
    <Stack>
      <Specimen title="Tabs" className="grid gap-6">
        <Tabs defaultValue="table">
          <TabList aria-label="Views">
            <Tab value="table">
              <Icon icon={Table2} size="sm" /> Table
            </Tab>
            <Tab value="board">
              <Icon icon={LayoutGrid} size="sm" /> Board
            </Tab>
            <Tab value="calendar" disabled>
              Calendar
            </Tab>
          </TabList>
          <TabPanel value="table" className="pt-3 text-sm text-ink-muted">
            Eight pages, sorted by due date.
          </TabPanel>
          <TabPanel value="board" className="pt-3 text-sm text-ink-muted">
            Four columns by status.
          </TabPanel>
        </Tabs>
        <Tabs variant="pill" defaultValue="open">
          <TabList aria-label="Comments">
            <Tab value="open">Open 2</Tab>
            <Tab value="resolved">Resolved 5</Tab>
          </TabList>
          <TabPanel value="open" className="pt-3 text-sm text-ink-muted">
            Two open threads.
          </TabPanel>
          <TabPanel value="resolved" className="pt-3 text-sm text-ink-muted">
            Five resolved threads.
          </TabPanel>
        </Tabs>
      </Specimen>
      <Specimen
        title="App icon"
        note="Zettel's own icon, from the drawing that the browser's tab has too. Beside the name before the app, and by itself over the heading of a screen that stands without the shell."
      >
        <State label="md">
          <p className="flex items-center gap-2.5 text-lg font-semibold tracking-title">
            <AppIcon />
            Zettel
          </p>
        </State>
        <State label="lg">
          <AppIcon size="lg" label="Zettel" />
        </State>
      </Specimen>
      <Specimen title="Avatar" note="Initials until the picture loads, and if it fails.">
        <State label="xs">
          <Avatar name="Mara Kessler" size="xs" tone="ink" />
        </State>
        <State label="sm">
          <Avatar name="Tobin Reyes" tone="cursor-1" />
        </State>
        <State label="md">
          <Avatar name="Ines Varga" size="md" tone="cursor-2" />
        </State>
        <State label="lg">
          <Avatar name="Juno Park" size="lg" />
        </State>
        <State label="broken picture">
          <Avatar name="Lev Aron" size="lg" src="/missing.png" />
        </State>
        <State label="group, max 3">
          <AvatarGroup label="Viewing now" people={people} size="md" />
        </State>
      </Specimen>
      <Specimen title="Badge">
        <Badge>3</Badge>
        <Badge>128</Badge>
        <Badge tone="neutral">Guest</Badge>
        <Badge tone="ok">Saved</Badge>
        <Badge tone="warn">Offline</Badge>
        <Badge tone="danger">Failed</Badge>
      </Specimen>
      <Specimen title="Tag" note="The tag palette. Every pair passes AA in both themes.">
        {tagColors.map((color) => (
          <Tag key={color} color={color}>
            {color}
          </Tag>
        ))}
        <Tag color="amber" dot>
          In review
        </Tag>
        <Tag color="green" dot>
          Done
        </Tag>
        <Tag color="blue" onRemove={() => undefined} removeLabel="Remove tag Sync">
          Sync
        </Tag>
      </Specimen>
      <Specimen title="Icon" note="One stroke, five sizes.">
        {iconSizes.map((size) => (
          <State key={size} label={size}>
            <Icon icon={FileText} size={size} />
          </State>
        ))}
        <State label="named">
          <Icon icon={Inbox} label="Inbox" className="text-accent-text" />
        </State>
      </Specimen>
      <Specimen
        title="Skeleton"
        note="Invisible for the first 150 ms."
        className="grid max-w-sm gap-2.5"
      >
        <Skeleton shape="block" className="h-7 w-40" />
        <Skeleton className="w-full" />
        <Skeleton className="w-3/4" />
        <div className="flex items-center gap-2.5">
          <Skeleton shape="circle" className="size-6" />
          <Skeleton className="w-32" />
        </div>
      </Specimen>
      <Specimen title="EmptyState">
        <EmptyState
          icon={Inbox}
          title="Nothing in your inbox"
          description="Mentions and replies to your comments arrive here."
          action={<Button variant="primary">Go to a page</Button>}
          className="w-full rounded-lg bg-sunken"
        />
      </Specimen>
      <Specimen title="VisuallyHidden" note="Read by screen readers, not drawn.">
        <span className="text-sm">
          3<VisuallyHidden> unread notifications</VisuallyHidden>
        </span>
      </Specimen>
    </Stack>
  );
}
