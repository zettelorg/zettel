import { Search } from "lucide-react";
import { useState } from "react";

import { Checkbox, FormError, Icon, Select, Switch, TextArea, TextField } from "../ui";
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
          label="Password"
          type="password"
          defaultValue="hunter2"
          error="Use at least 12 characters."
        />
        <TextField
          label="Search people"
          hideLabel
          placeholder="Add people, groups or emails"
          iconStart={<Icon icon={Search} />}
        />
        <TextField label="Owner" defaultValue="Mara K." disabled />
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
      <Specimen title="FormError" note="For a whole form. It is announced when it appears.">
        <FormError>That email and password do not match an account.</FormError>
      </Specimen>
    </Stack>
  );
}
