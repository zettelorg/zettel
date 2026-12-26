import { useMutation } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { KeyRound, LogOut, ServerCog, UserRound } from "lucide-react";

import {
  Avatar,
  Menu,
  MenuCheckboxItem,
  MenuGroup,
  MenuItem,
  MenuSeparator,
  themePreferences,
  VisuallyHidden,
  useTheme,
  type ThemePreference,
} from "@/ui";

import { signOut, useMe } from "../session";

const themeNames = {
  system: "System",
  light: "Light",
  dark: "Dark",
} as const satisfies Record<ThemePreference, string>;

/** One of the three always holds, so choosing the chosen one changes nothing. */
function ThemeChoice() {
  const { preference, setPreference } = useTheme();
  return (
    <MenuGroup label="Theme">
      {themePreferences.map((theme) => (
        <MenuCheckboxItem
          key={theme}
          checked={preference === theme}
          onCheckedChange={() => setPreference(theme)}
        >
          {themeNames[theme]}
        </MenuCheckboxItem>
      ))}
    </MenuGroup>
  );
}

/** Behind the person's initials, at the end of the top bar: their own pages, the theme, the way out. */
export function AccountMenu() {
  const { display_name: name, email, instance_role: role } = useMe();
  // A sign-out that fails says so in a toast, and the person is still signed in.
  const leave = useMutation({ mutationFn: signOut });
  return (
    <Menu
      align="end"
      trigger={
        <button
          type="button"
          className="ml-auto grid size-control shrink-0 place-items-center rounded-full hover:bg-hover data-popup-open:bg-hover"
        >
          <Avatar name={name} size="md" tone="ink" decorative />
          <VisuallyHidden>Account: {name}</VisuallyHidden>
        </button>
      }
    >
      <div className="max-w-64 px-2 pt-1.5 pb-1">
        <p className="truncate font-medium">{name}</p>
        <p className="truncate text-xs text-ink-muted">{email}</p>
      </div>
      <MenuSeparator />
      <MenuItem icon={UserRound} render={<Link to="/account/profile" />}>
        Profile
      </MenuItem>
      <MenuItem icon={KeyRound} render={<Link to="/account/security" />}>
        Security
      </MenuItem>
      {role === "admin" && (
        <MenuItem icon={ServerCog} render={<Link to="/admin/users" />}>
          Server admin
        </MenuItem>
      )}
      <MenuSeparator />
      <ThemeChoice />
      <MenuSeparator />
      <MenuItem icon={LogOut} disabled={leave.isPending} onClick={() => leave.mutate()}>
        Sign out
      </MenuItem>
    </Menu>
  );
}
