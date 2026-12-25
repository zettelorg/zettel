/**
 * Every type that crosses the HTTP boundary, re-exported from the files ts-rs
 * generates out of `crates/api` (`mise run gen`).
 *
 * This barrel is the only module allowed to import from `./generated/` (an
 * eslint rule enforces it), and `types.test.ts` fails if a generated type is
 * missing here. Never declare a type for API JSON by hand: change the Rust type
 * and regenerate. The barrel lives outside `generated/` because the generator
 * owns that directory and deletes anything it did not write.
 */
export type { AcceptInvite } from "./generated/AcceptInvite";
export type { AccessLevel } from "./generated/AccessLevel";
export type { AccessListId } from "./generated/AccessListId";
export type { AccountStatus } from "./generated/AccountStatus";
export type { AdminUser } from "./generated/AdminUser";
export type { ApiErrorBody } from "./generated/ApiErrorBody";
export type { ApiErrorCode } from "./generated/ApiErrorCode";
export type { ApiToken } from "./generated/ApiToken";
export type { ApiTokenId } from "./generated/ApiTokenId";
export type { ApiTokenSecret } from "./generated/ApiTokenSecret";
export type { AuditAction } from "./generated/AuditAction";
export type { AuditEntry } from "./generated/AuditEntry";
export type { AuditEntryId } from "./generated/AuditEntryId";
export type { AuditPage } from "./generated/AuditPage";
export type { ChangePassword } from "./generated/ChangePassword";
export type { ClaimInstance } from "./generated/ClaimInstance";
export type { CopyableLink } from "./generated/CopyableLink";
export type { CreatedApiToken } from "./generated/CreatedApiToken";
export type { CreatedInvite } from "./generated/CreatedInvite";
export type { DisplayName } from "./generated/DisplayName";
export type { EmailAddress } from "./generated/EmailAddress";
export type { Group } from "./generated/Group";
export type { GroupId } from "./generated/GroupId";
export type { GroupInput } from "./generated/GroupInput";
export type { GroupName } from "./generated/GroupName";
export type { GuestLevel } from "./generated/GuestLevel";
export type { Health } from "./generated/Health";
export type { HealthStatus } from "./generated/HealthStatus";
export type { Icon } from "./generated/Icon";
export type { Info } from "./generated/Info";
export type { InstanceRole } from "./generated/InstanceRole";
export type { Invite } from "./generated/Invite";
export type { InviteId } from "./generated/InviteId";
export type { InviteLabel } from "./generated/InviteLabel";
export type { InviteLifetime } from "./generated/InviteLifetime";
export type { InvitePage } from "./generated/InvitePage";
export type { InvitePreview } from "./generated/InvitePreview";
export type { InviteRole } from "./generated/InviteRole";
export type { InviteStatus } from "./generated/InviteStatus";
export type { InviteToken } from "./generated/InviteToken";
export type { InviteTokenInput } from "./generated/InviteTokenInput";
export type { InviteViewer } from "./generated/InviteViewer";
export type { InviteeAccount } from "./generated/InviteeAccount";
export type { Item } from "./generated/Item";
export type { ItemId } from "./generated/ItemId";
export type { ItemName } from "./generated/ItemName";
export type { LoginRequest } from "./generated/LoginRequest";
export type { Me } from "./generated/Me";
export type { Member } from "./generated/Member";
export type { NewApiToken } from "./generated/NewApiToken";
export type { NewInvite } from "./generated/NewInvite";
export type { NewItem } from "./generated/NewItem";
export type { NewPassword } from "./generated/NewPassword";
export type { NewWorkspace } from "./generated/NewWorkspace";
export type { PageId } from "./generated/PageId";
export type { PageTitle } from "./generated/PageTitle";
export type { PasswordInput } from "./generated/PasswordInput";
export type { Person } from "./generated/Person";
export type { Position } from "./generated/Position";
export type { ResetPassword } from "./generated/ResetPassword";
export type { ResetToken } from "./generated/ResetToken";
export type { SessionDevice } from "./generated/SessionDevice";
export type { SessionId } from "./generated/SessionId";
export type { SessionInfo } from "./generated/SessionInfo";
export type { SessionState } from "./generated/SessionState";
export type { SetupToken } from "./generated/SetupToken";
export type { SpaceId } from "./generated/SpaceId";
export type { SpaceName } from "./generated/SpaceName";
export type { TakeoverReason } from "./generated/TakeoverReason";
export type { Timestamp } from "./generated/Timestamp";
export type { TokenLifetime } from "./generated/TokenLifetime";
export type { TokenName } from "./generated/TokenName";
export type { TokenScope } from "./generated/TokenScope";
export type { UpdateMember } from "./generated/UpdateMember";
export type { UpdateProfile } from "./generated/UpdateProfile";
export type { UpdateUser } from "./generated/UpdateUser";
export type { UpdateWorkspace } from "./generated/UpdateWorkspace";
export type { UserChange } from "./generated/UserChange";
export type { UserId } from "./generated/UserId";
export type { WorkspaceId } from "./generated/WorkspaceId";
export type { WorkspaceName } from "./generated/WorkspaceName";
export type { WorkspaceRole } from "./generated/WorkspaceRole";
export type { WorkspaceSlug } from "./generated/WorkspaceSlug";
export type { WorkspaceSummary } from "./generated/WorkspaceSummary";
