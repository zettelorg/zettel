import { type ComponentType, useEffect, useState } from "react";

import type { AssistantProps } from "@/features/assistant";
import { fetched } from "@/lib/fetched-code";
import { showToast } from "@/ui";

const code = fetched(() => import("@/features/assistant"));

/**
 * The assistant, once its code is here. One that could not be fetched is asked for again when somebody opens it next, or
 * when the connection is back: `lazy` of React would remember the failure, and take the whole shell with it.
 */
export function AssistantPanel(props: AssistantProps) {
  const { open, onClose } = props;
  const [loaded, setLoaded] = useState<{ Assistant: ComponentType<AssistantProps> } | null>(null);
  const isMissing = loaded === null;
  useEffect(() => {
    if (!isMissing) return;
    let isOver = false;
    const load = () => {
      code().then(
        ({ Assistant }) => {
          if (!isOver) setLoaded({ Assistant });
        },
        () => {
          if (isOver || !open) return;
          onClose();
          showToast({
            title: "The assistant could not be loaded",
            description: "Try again in a moment.",
            tone: "danger",
          });
        },
      );
    };
    load();
    window.addEventListener("online", load);
    return () => {
      isOver = true;
      window.removeEventListener("online", load);
    };
  }, [isMissing, open, onClose]);
  return loaded && <loaded.Assistant {...props} />;
}
