import type { AiConnection, AiProvider } from "@/api/types";

export type PresetName = "claude" | "openai" | "ollama" | "other";

interface Preset {
  label: string;
  provider: AiProvider;
  address: string;
  /** Under the address. */
  hint: string;
  asksForKey: boolean;
}

/** What most people connect, filled in as far as it is the same for everybody. */
export const presets: Record<PresetName, Preset> = {
  claude: {
    label: "Claude",
    provider: "claude",
    address: "https://api.anthropic.com",
    hint: "The Claude API. The key comes from the Claude Console.",
    asksForKey: true,
  },
  openai: {
    label: "OpenAI",
    provider: "compatible",
    address: "https://api.openai.com/v1",
    hint: "The key comes from the OpenAI platform.",
    asksForKey: true,
  },
  ollama: {
    label: "Ollama, on a machine of your own",
    provider: "compatible",
    address: "http://host.docker.internal:11434/v1",
    hint: "The machine as this server reaches it. In a container, localhost is the container itself.",
    asksForKey: false,
  },
  other: {
    label: "Another one that speaks like OpenAI",
    provider: "compatible",
    address: "",
    hint: "What the provider calls its base URL, mostly with /v1 at the end.",
    asksForKey: false,
  },
};

export const presetOrder = ["claude", "openai", "ollama", "other"] as const satisfies PresetName[];

/** The kind that a connection was made from, as far as its address tells. */
export function presetOf({ provider, address }: AiConnection): PresetName {
  if (provider === "claude") return "claude";
  return address === presets.openai.address ? "openai" : "other";
}
