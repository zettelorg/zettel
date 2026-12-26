import { MonitorSmartphone } from "lucide-react";

import { errorCode } from "@/api/errors";
import type { SessionDevice, SessionInfo } from "@/api/types";
import {
  ListSection,
  onSingleClick,
  RowTitle,
  said,
  Section,
  When,
  type Column,
} from "@/features/settings";
import { Badge, Button, FormError } from "@/ui";

import { describeDevice } from "./devices";
import { useDevices, useSignOut } from "./use-security";

/** Whether a device can be signed out from here. This one is signed out with the app's menu. */
const canSignOut: Record<SessionDevice, boolean> = { this: false, other: true };

const columns: Column<SessionInfo>[] = [
  {
    id: "device",
    header: "Device",
    cell: (device) => (
      <RowTitle
        title={describeDevice(device.user_agent)}
        badges={!canSignOut[device.device] && <Badge tone="ok">This device</Badge>}
        detail={
          <>
            Active <When at={device.last_seen_at} form="relative" /> ·{" "}
            {device.ip ?? "address unknown"}
          </>
        }
      />
    ),
  },
  {
    id: "since",
    header: "Signed in",
    show: "wide",
    cell: (device) => <When at={device.created_at} form="date" />,
  },
];

/** Every browser that is signed in, with a way to sign the others out, one or all. */
export function DevicesSection() {
  const devices = useDevices();
  const signOut = useSignOut();
  // Until the list is back: a device leaves it then, and the ones below move up.
  const leaving = signOut.isPending ? signOut.variables : null;
  const others = devices.data?.some((device) => canSignOut[device.device]) ?? false;
  return (
    <Section
      title="Devices"
      description="The browsers that are signed in to your account. If you do not recognise one, sign it out and change your password."
    >
      {/* "No such session" is what was wanted: the list, asked again, shows it. */}
      {signOut.isError && errorCode(signOut.error) !== "not_found" && (
        <FormError className="mb-4">Nothing was signed out. {said(signOut.error)}</FormError>
      )}
      <ListSection
        query={devices}
        what="your devices"
        caption="Devices signed in to your account"
        columns={columns}
        rowKey={(device) => device.id}
        actions={(device) =>
          canSignOut[device.device] && (
            <Button
              aria-label={`Sign out ${describeDevice(device.user_agent)}`}
              loading={leaving === device.id}
              disabled={leaving !== null && leaving !== device.id}
              // The row moves up when the one above it goes, under a pointer that may click twice.
              onClick={onSingleClick(() => signOut.mutate(device.id))}
            >
              Sign out
            </Button>
          )
        }
        empty={{ icon: MonitorSmartphone, title: "No device is signed in" }}
      />
      {others && (
        <Button
          className="mt-4"
          loading={leaving === "others"}
          disabled={leaving !== null && leaving !== "others"}
          onClick={() => signOut.mutate("others")}
        >
          Sign out all other devices
        </Button>
      )}
    </Section>
  );
}
