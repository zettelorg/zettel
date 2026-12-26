import { Search } from "lucide-react";
import { useState } from "react";

import {
  Callout,
  Checkbox,
  CopyField,
  FormError,
  Icon,
  PasswordField,
  Select,
  Switch,
  TextArea,
  TextField,
} from "../ui";
import { galleryParam, Specimen, Stack } from "./parts";

type Access = "full" | "edit" | "comment" | "view" | "none";

const levels = [
  { value: "full", label: "Full access" },
  { value: "edit", label: "Can edit" },
  { value: "comment", label: "Can comment" },
  { value: "view", label: "Can view" },
  { value: "none", label: "No access", disabled: true },
] as const;

export function Forms() {
  const [access, setAccess] = useState<Access>("edit");
  const [restricted, setRestricted] = useState(false);
  return (
    <Stack>
      <Specimen title="TextField" className="grid items-start gap-5 shell:grid-cols-2">
        <TextField label="Workspace name" defaultValue="Fernhill" />
        <TextField label="Email" type="email" placeholder="name@example.org" />
        <TextField
          label="Slug"
          defaultValue="fernhill"
          description="Lower-case letters, digits and hyphens."
        />
        <TextField
          label="Search people"
          hideLabel
          placeholder="Add people, groups or emails"
          iconStart={<Icon icon={Search} />}
        />
        <TextField label="Owner" defaultValue="Mara K." disabled />
      </Specimen>
      <Specimen title="PasswordField" className="grid items-start gap-5 shell:grid-cols-2">
        <PasswordField label="Password" autoComplete="current-password" defaultValue="hunter2" />
        <PasswordField
          label="New password"
          autoComplete="new-password"
          defaultValue="hunter2"
          error="Use at least 10 characters."
        />
      </Specimen>
      <Specimen
        title="CopyField"
        note="Without HTTPS the browser refuses to copy. The text is then selected instead."
        className="grid max-w-md"
      >
        <CopyField
          label="Invite link"
          value="https://notes.example/invite#0a1b2c3d4e5f60718293a4b5c6d7e8f9"
          description="Whoever opens it first joins the workspace."
        />
      </Specimen>
      <Specimen title="TextArea" className="grid items-start gap-5 shell:grid-cols-2">
        <TextArea label="Description" placeholder="What is this space for?" />
        <TextArea
          label="Reply"
          defaultValue="Looks right to me."
          error="The comment could not be sent. Try again."
        />
      </Specimen>
      <Specimen title="Checkbox">
        <Checkbox label="Unchecked" />
        <Checkbox label="Checked" defaultChecked />
        <Checkbox label="Some subpages" indeterminate />
        <Checkbox label="Disabled" disabled />
        <Checkbox label="Disabled, checked" disabled defaultChecked />
        <Checkbox
          label="Include subpages"
          description="Everything under this page is shared too."
        />
      </Specimen>
      <Specimen title="Switch" className="grid max-w-md gap-2">
        <Switch
          label="Restrict this page"
          description="Stop inheriting from Engineering. Only people added here keep access."
          checked={restricted}
          onCheckedChange={setRestricted}
        />
        <Switch label="Public link" description="Read-only, without subpages." defaultChecked />
        <Switch label="Include subpages" disabled />
      </Specimen>
      <Specimen title="Select" note="Type a letter to jump to an option." className="items-end">
        <Select
          label="Access"
          options={levels}
          value={access}
          onValueChange={setAccess}
          defaultOpen={galleryParam("open") === "select"}
          className="w-44"
        />
        <Select label="Role" options={levels} placeholder="Choose a role" className="w-44" />
        <Select label="Level" hideLabel variant="ghost" options={levels} defaultValue="comment" />
        <Select label="Locked" options={levels} defaultValue="view" disabled className="w-44" />
        <Select
          label="Default access"
          options={levels}
          placeholder="Choose a level"
          description="For people added later."
          error="Choose a level before inviting."
          className="w-52"
        />
      </Specimen>
      <Specimen
        title="Callout"
        note="Something to know before going on. It is not announced."
        className="grid max-w-md"
      >
        <Callout>Invites stop working when the person who made them leaves.</Callout>
        <Callout tone="ok" title="Two-step sign-in is on" />
        <Callout tone="warn" title="Copy this link now">
          It is not shown again.
        </Callout>
        <Callout tone="danger" title="This cannot be undone">
          Every page in the workspace is deleted with it.
        </Callout>
      </Specimen>
      <Specimen title="FormError" note="For a whole form. It is announced when it appears.">
        <FormError>That email and password do not match an account.</FormError>
      </Specimen>
    </Stack>
  );
}
