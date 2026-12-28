import { Section } from "@/features/settings";
import { install, useInstallOffer } from "@/lib/install-offer";
import { INSTALLED_QUERY } from "@/lib/installed";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { Button } from "@/ui";

/** How somebody installs Zettel where the browser gives the app no button for it. */
type Way = "share" | "dock" | "menu" | "insecure";

const ways: Record<Way, string> = {
  share: "Open the Share menu of the browser and choose “Add to Home Screen”.",
  dock: "Open the File menu of Safari and choose “Add to Dock”.",
  menu: "Look in the menu of the browser for “Install” or “Add to Home screen”. If Zettel is installed already, open it from its icon.",
  insecure:
    "A browser installs Zettel only from an address that starts with https://, which this one does not.",
};

/** Which of the ways this browser has, as far as it says what it is. */
export function wayHere(): Way {
  if (!window.isSecureContext) return "insecure";
  const { platform, userAgent, maxTouchPoints } = navigator;
  // A tablet of Apple's calls itself a Mac, and has a screen to touch.
  if (/iPhone|iPad|iPod/.test(platform) || (platform.startsWith("Mac") && maxTouchPoints > 1)) {
    return "share";
  }
  const safari = userAgent.includes("Safari/") && !/Chrom|Edg\/|Firefox\//.test(userAgent);
  return platform.startsWith("Mac") && safari ? "dock" : "menu";
}

const words = "max-w-[64ch] text-sm text-pretty";

/**
 * That Zettel can be installed, said where somebody looks for it and nowhere else. With a button
 * where the browser offers to install, and otherwise with where the browser keeps that itself.
 */
export function InstallSection() {
  const installed = useMediaQuery(INSTALLED_QUERY);
  const offered = useInstallOffer();
  if (installed) {
    return (
      <Section title="Install Zettel">
        <p className={words}>Zettel is installed here. This is its own window.</p>
      </Section>
    );
  }
  return (
    <Section
      title="Install Zettel"
      description="Zettel can have an icon of its own and open in a window of its own, without the bars of the browser around it. It still needs a connection."
    >
      {offered ? (
        <Button variant="outline" onClick={install}>
          Install…
        </Button>
      ) : (
        <p className={words}>{ways[wayHere()]}</p>
      )}
    </Section>
  );
}
