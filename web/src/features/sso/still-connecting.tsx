import type { ProviderName } from "@/api/types";
import { clearConnecting } from "@/lib/connecting";
import { Button, Callout } from "@/ui";

/**
 * In the place of the provider's button, for somebody whose attempt to connect their account did not
 * work out. That button would sign them in as somebody new.
 */
export function StillConnecting({ provider }: { provider: ProviderName }) {
  return (
    <Callout
      tone="neutral"
      title={`Your account is not connected to ${provider} yet`}
      action={
        <Button size="sm" onClick={clearConnecting}>
          Do not connect it
        </Button>
      }
    >
      Type the address and password of the account you have here once more, and connect {provider}{" "}
      to it.
    </Callout>
  );
}
