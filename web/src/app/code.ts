import { fetched } from "@/lib/fetched-code";

/**
 * The code of the screens. Each of these is a chunk of its own, loaded when one of its screens is
 * first shown. All of them go through `fetched`, so that a test can wait for what is under way
 * when it ends.
 */
export const shell = fetched(() => import("./shell"));
export const auth = fetched(() => import("@/features/auth"));
export const account = fetched(() => import("@/features/account"));
export const settings = fetched(() => import("@/features/settings"));
export const admin = fetched(() => import("@/features/admin"));
export const sso = fetched(() => import("@/features/sso"));
export const tree = fetched(() => import("@/features/tree"));
export const finder = fetched(() => import("@/features/switcher"));
export const personal = fetched(() => import("@/features/home"));
export const page = fetched(() => import("@/features/page"));
export const inbox = fetched(() => import("@/features/inbox"));
export const trash = fetched(() => import("@/features/trash"));
export const spaces = fetched(() => import("@/features/spaces"));
export const orphans = fetched(() => import("@/features/orphans"));
export const tags = fetched(() => import("@/features/tags"));
export const assistant = fetched(() => import("@/features/ai-settings"));
export const imports = fetched(() => import("@/features/imports"));
export const capture = fetched(() => import("@/features/capture"));
