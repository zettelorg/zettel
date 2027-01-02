//! Wire types for the HTTP API.
//!
//! Every type here derives three things, and each derive is one of the three
//! places the type shows up:
//!
//! - `serde` — the JSON the server actually sends;
//! - `utoipa::ToSchema` — its schema in `api/openapi.json`;
//! - `ts_rs::TS` — its TypeScript twin in `web/src/api/generated/`.
//!
//! Because all three come from one definition they cannot drift apart, and
//! `cargo run -p zettel-server --bin gen -- --check` fails CI if the committed
//! generated files are stale.
//!
//! # The rule for wire types
//!
//! Every type that crosses the HTTP boundary (request bodies, response bodies,
//! error bodies, and every type they contain) lives in this crate, derives
//! `Serialize`/`Deserialize` + `ToSchema` + `TS`, and is reachable from
//! [`export_typescript`]. The web UI imports these generated types (through
//! `web/src/api/types.ts`) and never declares its own shape for API JSON.
//!
//! This is enforced, not merely conventional: `crates/server/tests/wire_types.rs`
//! fails when the schemas in the OpenAPI document and the files
//! [`export_typescript`] writes differ in either direction. A DTO a route uses
//! but that is missing here fails `mise run test:rust`, and so does a type
//! exported here that the OpenAPI document never mentions (register it under
//! `components(schemas(..))` in `openapi.rs` if no route references it yet).
//!
//! # ts-rs conventions
//!
//! - Doc comments become JSDoc in the generated TypeScript, so document the
//!   type here, once.
//! - `serde` renames are honoured (the `serde-compat` feature), so the TS
//!   field and variant names are the JSON ones.
//! - `Option<T>` is emitted as `T | null`, matching serde's default of writing
//!   `null`. If a field is instead omitted when absent
//!   (`#[serde(default, skip_serializing_if = "Option::is_none")]`), ts-rs
//!   emits `field?: T` on its own; `#[ts(optional)]` is only for the rare
//!   field that is omitted by some other means.
//! - 64/128-bit integers become `bigint`, which `JSON.parse` never produces.
//!   Do not put `i64`/`u64` on the wire: use `i32`/`u32` (or `f64`) when the
//!   value fits in a JS number, or a string newtype (an id, a decimal) when it
//!   does not.
//!
//! # Requests
//!
//! The body of a request is a flat struct: plain fields, and no union in it. What its fields mean together is one
//! type that is not on the wire, which `TryFrom` makes of it: see `place.rs`. A combination that means nothing is a
//! [`WrongField`]. Fields that it does not have are refused by the server for every route, from the document, so no
//! type says `deny_unknown_fields`. `null` says the same as nothing for a field that may be left out. Where it says
//! more, the field has to be there: `body::decided`.
//!
//! # Ids and names
//!
//! Declare them with the macros in `newtypes.rs`, one line each: `wire_id!` for an id, which is read
//! as `id_text.rs` says and becomes a branded string in TypeScript, and `wire_name!` for short text that is trimmed,
//! bounded, visible and free of control characters. `wire_secret!` is for secrets and hides the value
//! from `Debug`, and `wire_bytes!` for bytes that say something to the server alone. Text with other
//! rules is in `text.rs`.

mod account;
mod activity;
mod admin;
mod ai;
mod app_sign_in;
mod audience;
mod audit;
mod blocks;
mod body;
mod collab;
mod comments;
mod conversation;
mod conversation_debug;
mod database;
mod editor;
mod error;
mod event;
mod export;
mod files;
mod grant;
mod href;
mod id_text;
mod ids;
mod import;
mod import_warning;
mod inbox;
mod invite;
mod limits;
pub mod line;
mod lists;
mod meaning;
mod member;
mod moments;
mod newtypes;
mod once;
mod page;
mod page_edit;
mod page_tree;
mod parts;
mod personal;
mod place;
mod previews;
mod property;
mod property_option;
mod public;
mod public_change;
mod public_values;
mod row_changes;
mod rows;
mod said_person;
mod saying;
mod scim;
mod search;
mod secret;
mod sent_file;
mod setup;
mod several;
mod sharing;
mod signs;
mod space;
mod sso;
mod sso_rules;
mod tags;
mod text;
mod text_help;
mod time;
mod token;
mod trash;
mod tree;
mod value;
mod version;
mod view;
mod words;
mod workspace;
mod write;

use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

pub use account::{
    AccountDeletion, ChangePassword, ClaimInstance, InstanceRole, LeftWorkspace, LoginRequest, Me,
    NewWorkspaces, PasswordResetDone, ResetAccount, ResetPassword, SessionDevice, SessionInfo,
    SessionKind, SessionList, SessionState, UpdateProfile, WorkspaceAfter,
};
pub use activity::{
    ActivityOutcome, TokenActivity, TokenActivityPage, TokenReads, TokenReadsList, TokenVia,
};
pub use admin::{
    AccountRole, AccountStatus, AdminUser, AdminUserList, AdminWorkspace, AdminWorkspaceList,
    CopyableLink, DisabledBy, UpdateUser, UserChange,
};
pub use ai::{
    AiAddress, AiAgreement, AiAgreementInput, AiCheck, AiCheckInput, AiChoice, AiConnection,
    AiConnectionInput, AiConnectionName, AiDestination, AiFailure, AiKey, AiKeyChange, AiKeyState,
    AiLongText, AiMaker, AiModel, AiModelCheck, AiModelList, AiModelName, AiModelResult, AiOff,
    AiOffer, AiOverview, AiPlace, AiProvider, AiReach, AiSaid, AiSecretKey, AiSettings,
    AiSettingsInput, AiStanding, AiTools, AiTrouble, AiWorkspace,
};
pub use app_sign_in::{
    AnswerAppSignIn, AppPort, AppSignIn, AppSignInAddress, AppSignInAnswer, AppSignInChallenge,
    AppSignInCode, AppSignInEnd, AppSignInPurpose, AppSignInQuestion, AppSignInState,
    AppSignInVerifier, ClaimAppSession,
};
pub use audience::{Audience, ReadersChange};
pub use audit::{AuditAction, AuditEntry, AuditPage, AuditVia};
pub use blocks::{
    Block, BlockColor, BlockContent, BlockId, CellKind, CellSpan, CodeLanguage, HeadingLevel,
    HtmlHeight, ID_ALPHABET, ImageAlign, ImageWidth, Indent, Inline, LongLines, Mark, MarkdownLoss,
    NumberError, TableCell, TableRow, TextExchange, TextKind, TodoState,
};
pub use body::{
    LastGoodBody, MarkdownBody, MarkdownExtent, MarkdownVersion, PageBody, PageList, PageVersion,
    PartNumber, RecoverBody, RecoveredBody, Subpage, Subpages,
};
pub use collab::{BodyPoint, EditRefusal, PageServerMessage, PresentPerson, StorageState};
pub use comments::{
    Comment, CommentAuthor, CommentBody, CommentBodyError, CommentNames, CommentQuote, CommentSaid,
    DocAnchor, LinkedPage, NamedInComments, SetThreadState, Thread, ThreadAnchor, ThreadList,
    ThreadState, ThreadStatus, ThreadWithComments,
};
pub use conversation::{
    AiBlock, AiContent, AiConversation, AiConversationEdit, AiConversationList,
    AiConversationTitle, AiConversationTurns, AiInline, AiLookup, AiMark, AiPage, AiQuestion,
    AiRevision, AiRunningTurn, AiSource, AiTableCell, AiTableRow, AiTurn, AiTurnFailure, AiTurnNow,
    AiTurnStanding, AiTurnState, NewAiConversation, NewAiTurn, kept_of_answer,
};
pub use database::{
    ColumnAndPlace, ColumnDraft, Database, DatabaseDraft, DatabaseParts, MoveColumn, MovedColumn,
    NewColumn, NewDatabase, PageKind,
};
pub use editor::{EditedThrough, Editor};
pub use error::{ApiErrorBody, ApiErrorCode, WrongBody, WrongField};
pub use event::WorkspaceEvent;
pub use export::{ExportEnd, ExportFormat, LastExport};
pub use files::{
    CopiedFile, CopiedFileList, CopyFiles, FetchFile, FileDisposition, FileKind, FileList,
    FileName, ShowFile, StoredFile, UploadedFile,
};
pub use grant::{
    AccessChanged, ChangedLevel, ChangedPeople, GivenLevel, GrantChange, GrantWish, LevelNow,
    LevelSet, LevelsChange, SetAccess, SetGrant, Sharee,
};
pub use href::{HrefCase, LinkHref, LinkTarget, WebLink, href_cases};
pub use id_text::{ID_FORMAT, IdText, is_stored_id};
pub use ids::{
    AccessListId, AiConnectionId, AiConversationId, AiTurnId, ApiTokenId, AppSignInId,
    AuditEntryId, CommentId, ConnectionId, FileId, GroupId, ImportId, InviteId, LinkPreviewId,
    MeaningTrialId, NotificationId, OptionId, PageId, PropertyId, PublicLinkId, SessionId, SpaceId,
    SsoRuleId, TagId, TextHelpId, ThreadId, TokenActivityId, UserId, VersionId, ViewId,
    ViewVersion, WorkspaceId,
};
pub use import::{
    EarlierFolder, EarlierFolderChoice, Import, ImportFile, ImportItem, ImportItemFilter,
    ImportItemState, ImportItems, ImportLeft, ImportList, ImportNeeds, ImportOutcome,
    ImportProblem, ImportReport, ImportRoom, ImportSkip, ImportSource, ImportStatus, ImportedNote,
    ItemOrdinal, ReportedLabels, SkipCount, StartImport, TagCandidate, TypeCount, UnlinkedChoice,
    WarningCount, WarningDetails, WarningText, WarningTotal,
};
pub use import_warning::ImportWarning;
pub use inbox::{
    Counted, Notification, NotificationAbout, NotificationKind, NotificationList,
    NotificationState, NotifiedPage, ReadThrough, SetNotificationState, Unread, UnreadWorkspace,
    UnreadWorkspaceList,
};
pub use invite::{
    AcceptInvite, CreatedInvite, GuestLevel, Invite, InviteGrant, InviteLifetime, InviteList,
    InvitePreview, InvitePreviewGrant, InviteRole, InviteStatus, InviteTokenInput, InviteViewer,
    InviteeAccount, NewInvite, NewInvitee,
};
pub use limits::{WIRE_LIMITS, WireLimits};
pub use meaning::{
    MeaningChoice, MeaningFit, MeaningFound, MeaningInfo, MeaningModel, MeaningModelInput,
    MeaningNumbers, MeaningOverview, MeaningPrefix, MeaningProblem, MeaningReader, MeaningReading,
    MeaningTrial, MeaningTrialInput, MeaningTrouble, MeaningUnfit, MeaningWords,
};
pub use member::{
    AfterGroup, Group, GroupFilling, GroupInput, GroupList, Member, MemberAccount, MemberList,
    Person, RemovedFromGroup, UpdateMember,
};
pub use newtypes::{
    Branded, BytesError, NameError, SecretError, is_forbidden, is_hex_secret, is_invisible,
};
pub use once::{CHANGE_KEY, ChangeKey, Made};
pub use page::{
    AboutPage, CreatedPage, DuplicatePage, DuplicatedPage, LiveOrTrashed, MovedPage, NewPage, Page,
    PageAndText, PageDraft, PageState, SubpageCopy,
};
pub use page_edit::{
    ChangePage, ChangedPage, IconOrNone, KnownTitles, KnownTitlesError, PageEdit, PageSwap,
    PageWas, Replacement, Swap,
};
pub use page_tree::{
    PageSpot, PageTree, SpaceGroup, SpacePlace, SubpageCount, TreeCursor, TreeCursorError,
    TreeDepth, TreeItem, TreeItemError, TreeItemId, TreeItemKind, TreePlace, TreeThing,
};
pub use parts::{InParts, Limit, ListLimit, NoNext, PartOf, WrongLimit};
pub use personal::{
    Favorite, FavoriteList, RecentCursor, RecentCursorError, RecentPage, RecentPageList,
    SetFavorite,
};
pub use place::{
    AccessChangeConsent, ListEnd, MovePage, NewPlace, OldPlace, PageMove, PageRestore, PlaceWas,
    SaidPlace, Side,
};
pub use previews::{
    FetchLinkPreview, LineError, LinkPreview, LinkPreviewContent, LinkPreviewLine, LinkPreviewList,
    LinkPreviewState, LinkPreviewUse, PreviewDescription, PreviewHost, PreviewTitle,
};
pub use property::{
    ChangeProperty, ChangedProperty, DatabaseOrNone, DeletedProperty, ListPlace, NewProperty,
    NewPropertyKind, Property, PropertyDetails, PropertyDraft, PropertyHome, PropertyKind,
    PropertyList, PropertyName, PropertyRef,
};
pub use property_option::{
    ChangeOption, ChangedOption, DeletedOption, NewOption, OptionEdit, OptionName, PropertyOption,
};
pub use public::{
    CreatedPublicLink, PagePublicLinks, PublicAbove, PublicBlock, PublicConsent, PublicContent,
    PublicInline, PublicLink, PublicLinkAddress, PublicLinkName, PublicLinkPage, PublicLinkPreview,
    PublicLinkSettings, PublicLinkStanding, PublicLinksAllowed, PublicLinksSwitch, PublicMark,
    PublicPage, PublicPageList, PublicPageRef, PublicReach, PublicTableCell, PublicTableRow,
    SetPublicLinks, ShownAddress, WorkspacePublicLink, WorkspacePublicLinks,
};
pub use public_change::{
    ChangePublicLink, ChangedPublicLink, PublicLinkEdit, PublicLinkEnd, PublicLinkField,
    PublicLinkNameInput,
};
pub use public_values::{
    PublicCell, PublicColumn, PublicDatabase, PublicGrouping, PublicNamedValue, PublicOption,
    PublicRow, PublicRowList, PublicRowsGroup, PublicValue, PublicView,
};
pub use row_changes::{
    ChangeRows, ChangedRow, ChangedRows, MoveRow, NewRow, RowDraft, RowMove, RowPage, RowValues,
    RowWas,
};
pub use rows::{
    Comparison, Direction, FilterGroup, Fits, GroupKey, MAX_FILTERS, Row, RowField, RowGroup,
    RowLimit, RowList, RowPlace, RowSort, RowStands, RowSubject, RowTest, RowsGroup, SearchRows,
    ShownDays,
};
pub use said_person::{PersonByWord, SaidPerson};
pub use saying::{
    AddComment, AddedComment, ChangedComment, CommentInput, CommentMarkdown, CommentPlace,
    CommentWords, NewThread, QuotedWords, Remark, ThreadStart, ThreadTarget,
};
pub use scim::{
    CreatedScimSecret, DecideScimHeld, NewScimSecret, OldScimSecret, ScimAccess, ScimDecision,
    ScimHeld, ScimHeldAccount, ScimSettings, ScimSilent, ScimWaiting, ScimWaitingFor,
};
pub use search::{
    DaySpan, Edge, Emphasis, FoundBy, FoundIn, FoundSpace, IndexProgress, IndexState, MeaningState,
    PathStep, QueryRead, ReadAs, SearchCertainty, SearchCount, SearchCoverage, SearchCursor,
    SearchHit, SearchIndexInfo, SearchLimit, SearchPlace, SearchRank, SearchReason, SearchRequest,
    SearchResponse, SearchSnippet, SearchSort, SearchText, TextPart, Typing,
};
pub use secret::{
    ApiTokenSecret, InviteToken, PublicLinkSecret, ResetToken, ScimSecret, SecretUrl, SetupToken,
};
pub use sent_file::{AndFiles, FileContent, FileContentError, FileSource, NewFile, SentFile};
pub use setup::{ColumnWidth, Pixels, PropertyOrNone, SaidRows, SaidSetup, WrongWidth};
pub use several::{
    MovePages, MovedPages, PagesMove, PagesNow, PagesRestore, PagesTagging, PagesWere, PlacedPage,
    ReadersOfPages, SeveralPages, TagPages, TaggedPages, TagsOfPage, TrashPages, TrashedPages,
};
pub use sharing::{
    AccessEntry, AccessLevel, AccessSource, AccessStanding, DirectGrant, Grantee, NewGuestInvite,
    OrphanPlace, OrphanedAccess, OrphanedAccessList, PageSharing, RestrictKeep, RestrictPage,
    SharingMode, SpaceSharing, Takeover,
};
pub use space::{
    ChangeSpace, NewSpace, Space, SpaceAssistant, SpaceAssistantInput, SpaceEdit, SpaceKind,
    SpaceList, SpaceOrder,
};
pub use sso::{
    AccountSignIn, ConfirmConnection, ConnectionKind, Disconnect, GroupEffect, GroupFill,
    GroupRule, LinkState, Loss, NewAccounts, PasswordSignIn, PasswordState, PendingConnection,
    ProviderChanges, ProviderCheck, ProviderGift, ProviderLink, SignInMethods, SsoFailure,
    SsoOverview, SsoProvider, SsoRedirect, SsoSettings, StartSso, UnlinkedAccount,
};
pub use sso_rules::{
    ChangeSsoRules, NewSsoRule, ProviderGroup, SsoRule, SsoRuleEdit, SsoRuleEffect, SsoRuleList,
    SsoRuleOutcome, SsoRulePlace, SsoRulePreview, SsoRuleStanding, StoredSsoRule,
};
pub use tags::{ChangeTag, MOST_TAGS_ON_A_PAGE, NewTag, Tag, TagEdit, TagList, TagName};
pub use text::{
    DisplayName, EmailAddress, GroupName, Icon, InviteLabel, NewPassword, OtherName, PageTitle,
    PasswordInput, Position, ProviderKey, ProviderName, ReturnPath, SINGLE_LINE,
    SINGLE_LINE_PATTERN, SpaceName, TakeoverReason, TextError, TokenName, WorkspaceName,
    WorkspaceSlug,
};
pub use text_help::{
    HelpAsked, HelpLanguage, HelpWish, NewTextHelp, TextChange, TextHelpNow, TextHelpState,
    TextTask,
};
pub use time::{Day, Timestamp};
pub use token::{
    ApiToken, ApiTokenList, CreatedApiToken, CurrentToken, McpWrites, NewApiToken, TokenLifetime,
    TokenPower, TokenReach, TokenScope,
};
pub use trash::{RestorePlace, TrashCursor, TrashCursorError, TrashPart, TrashedPage};
pub use tree::{PageNode, PageNodeList, PageOrder, ParentRef, PlaceNow, Placement, TreePage};
pub use value::{
    CellNumber, CellText, ChangeValues, ChangedValues, NamedValue, NotFinite, PageProperty,
    PagePropertyList, PropertyValue, RelatedPage, RelatedState, SaidValue, SaidValues, ValueChange,
    ValueEdit, ValuesWere,
};
pub use version::{
    BlockChange, CompareWith, KeptVersion, RenameVersion, RestoreLoss, RestoredVersion,
    VersionBody, VersionCause, VersionChange, VersionChanges, VersionList, VersionMarkdown,
    VersionName, VersionNameInput,
};
pub use view::{
    ChangeView, ChangedView, MissingInView, NewView, View, ViewLayout, ViewName, ViewSeen,
    ViewSetup,
};
pub use words::UnknownWord;
pub use workspace::{NewWorkspace, UpdateWorkspace, WorkspaceRole, WorkspaceSummary};
pub use write::{
    BlocksMode, BodyWrite, ExchangedPiece, HeadingWords, MarkdownWrite, WriteBody, WriteMarkdown,
    WriteMode, WrittenBody, WrittenMarkdown,
};

/// Liveness of the server, plus the state of its dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Health {
    pub status: HealthStatus,
}

/// What a responding server reports about itself. A server that answers at
/// all is alive; the variant says whether its dependencies are too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    /// The server and every dependency (the database) are reachable.
    Ok,
    /// The server is up but a dependency (the database) is not answering.
    Degraded,
}

/// Build metadata for the running server, and what it offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Info {
    pub name: String,
    pub version: String,
    /// Which build of the browser's app the server has. The app has the same text in itself, so an open tab sees whether
    /// it is another one by now. `null` for a server without one.
    pub ui: Option<String>,
    /// Whether somebody who edits a page can have this server fetch what a link leads to.
    pub link_previews: Offered,
    /// Whether pages show videos, maps and the like of other sites, once their reader has agreed.
    pub embeds: Offered,
}

/// Whether this server has something, as its admin has set it up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Offered {
    #[default]
    On,
    Off,
}

/// Writes one `.ts` file per API type into `dir`.
///
/// This is an explicit function rather than `#[ts(export)]`, which would emit
/// the bindings as a side effect of `cargo test`. Each module lists its own
/// root types in an `export` function, called here;
/// `export_all` also writes the types each one references. The
/// `crates/server/tests/wire_types.rs` test fails if this list and the OpenAPI
/// document disagree.
///
/// # Errors
///
/// Returns [`ts_rs::ExportError`] if a file cannot be written.
pub fn export_typescript(dir: &Path) -> Result<(), ts_rs::ExportError> {
    // `bigint` is ts-rs's default too; it is spelled out because it is a wire
    // decision (see the module docs), not an accident of the default.
    let config = ts_rs::Config::new()
        .with_out_dir(dir)
        .with_large_int("bigint");
    Health::export_all(&config)?;
    Info::export_all(&config)?;
    error::export(&config)?;
    ids::export(&config)?;
    once::export(&config)?;
    text::export(&config)?;
    secret::export(&config)?;
    account::export(&config)?;
    admin::export(&config)?;
    workspace::export(&config)?;
    member::export(&config)?;
    invite::export(&config)?;
    token::export(&config)?;
    trash::export(&config)?;
    audience::export(&config)?;
    audit::export(&config)?;
    activity::export(&config)?;
    sharing::export(&config)?;
    grant::export(&config)?;
    space::export(&config)?;
    editor::export(&config)?;
    tree::export(&config)?;
    page::export(&config)?;
    page_edit::export(&config)?;
    page_tree::export(&config)?;
    parts::export(&config)?;
    place::export(&config)?;
    several::export(&config)?;
    personal::export(&config)?;
    previews::export(&config)?;
    public::export(&config)?;
    public_change::export(&config)?;
    public_values::export(&config)?;
    sso::export(&config)?;
    sso_rules::export(&config)?;
    app_sign_in::export(&config)?;
    scim::export(&config)?;
    blocks::export(&config)?;
    body::export(&config)?;
    write::export(&config)?;
    version::export(&config)?;
    collab::export(&config)?;
    export::export(&config)?;
    files::export(&config)?;
    sent_file::export(&config)?;
    tags::export(&config)?;
    property::export(&config)?;
    property_option::export(&config)?;
    value::export(&config)?;
    view::export(&config)?;
    row_changes::export(&config)?;
    rows::export(&config)?;
    database::export(&config)?;
    comments::export(&config)?;
    saying::export(&config)?;
    inbox::export(&config)?;
    import::export(&config)?;
    search::export(&config)?;
    ai::export(&config)?;
    meaning::export(&config)?;
    conversation::export(&config)?;
    text_help::export(&config)?;
    event::export(&config)
}
