//! Labels and relations.
//!
//! What an attribute says is in the metadata that is kept of each note. In memory there is only what the import itself
//! needs, because a collection can have a million of them.

use std::sync::Arc;

use super::details::Budget;
use super::json::Fields;
use super::{MetaError, Oddities};

/// Labels that make a code note a program for Trilium.
const SCRIPT_LABELS: [&str; 3] = ["customRequestHandler", "run", "widget"];

/// Whether this label makes a code note a program for Trilium.
fn is_script_label(name: &str) -> bool {
    SCRIPT_LABELS.contains(&name)
}

/// The other labels that Trilium acts on itself, from its public user guide and from exports of version
/// 0.109. They say how a note behaves, not what it is about. Sorted.
const SYSTEM_LABELS: [&str; 88] = [
    "aiQuickAction",
    "appCss",
    "appTheme",
    "appThemeBase",
    "archived",
    "autoReadOnlyDisabled",
    "bookZoomLevel",
    "bookmarkFolder",
    "bookmarkOpenMode",
    "bookmarked",
    "calendarRoot",
    "clipperInbox",
    "collection",
    "color",
    "cssClass",
    "customFont",
    "customResourceProvider",
    "dateNote",
    "datePattern",
    "disableInclusion",
    "disableVersioning",
    "displayRelations",
    "docName",
    "docUrl",
    "enableQuarterNote",
    "enableWeekNote",
    "excludeFromExport",
    "excludeFromLlm",
    "excludeFromNoteMap",
    "executeButton",
    "executeDescription",
    "expanded",
    "fileSize",
    "fullContentWidth",
    "geoShape",
    "geolocation",
    "hideChildrenOverview",
    "hidePromotedAttributes",
    "hideRelations",
    "iconClass",
    "iconPack",
    "inbox",
    "indentWithTabs",
    "keepCurrentHoisting",
    "keyboardShortcut",
    "monthNote",
    "monthPattern",
    "newNotesOnTop",
    "notificationGroup",
    "originalFileName",
    "pageSize",
    "pageUrl",
    "printLandscape",
    "printMargins",
    "printPageSize",
    "printScale",
    "quarterNote",
    "quarterPattern",
    "readOnly",
    "runAtHour",
    "runOnInstance",
    "searchHome",
    "sortDirection",
    "sortFoldersFirst",
    "sortLocale",
    "sortNatural",
    "sorted",
    "sqlConsoleHome",
    "subtreeHidden",
    "tabWidth",
    "template",
    "titleTemplate",
    "top",
    "versioningLimit",
    "viewType",
    "webViewSrc",
    "weekNote",
    "weekPattern",
    "workspace",
    "workspaceCalendarRoot",
    "workspaceIconClass",
    "workspaceInbox",
    "workspaceSearchHome",
    "workspaceTabBackgroundColor",
    "workspaceTemplate",
    "wrapLines",
    "yearNote",
    "yearPattern",
];

/// Families of such labels, recognised by how they start.
const SYSTEM_PREFIXES: [&str; 2] = ["share", "reminder"];

/// Whether Trilium itself gives this label a meaning, so that it is no use as a tag.
fn is_system_label(name: &str) -> bool {
    let is_family_member = |prefix: &&str| {
        name.strip_prefix(*prefix)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
    };
    is_script_label(name)
        || SYSTEM_LABELS.binary_search(&name).is_ok()
        || SYSTEM_PREFIXES.iter().any(is_family_member)
}

/// What the attributes of a note say.
#[derive(Debug, Default)]
pub(super) struct Attributes {
    pub(super) labels: Vec<Arc<str>>,
    pub(super) others: u32,
    pub(super) is_script: bool,
    pub(super) oddities: Oddities,
    pub(super) malformed: usize,
}

const FIELDS: &[&str] = &["type", "name", "value"];

impl Attributes {
    pub(super) fn add(&mut self, item: &str, budget: &mut Budget) -> Result<(), MetaError> {
        let read = Fields::read(item, FIELDS);
        let read = read.and_then(|it| Some((it.text("type")?, it.text("name")?, it.text("value"))));
        let Some((kind, name, value)) = read else {
            self.malformed += 1;
            return Ok(());
        };
        let is_label = kind == "label";
        self.is_script |= is_label && is_script_label(&name);
        // A colon marks a definition or a template instruction: `label:x`, `relation:x`, `child:x`.
        if is_label && value.is_none() && !name.contains(':') && !is_system_label(&name) {
            self.labels.push(budget.word(&name)?);
            return Ok(());
        }
        self.others = self.others.saturating_add(1);
        // The first one with a value counts.
        let kept = match (kind.as_str(), name.as_str()) {
            ("label", "viewType") => &mut self.oddities.view,
            ("label", "originalFileName") => &mut self.oddities.file_name,
            ("label", "searchString") => &mut self.oddities.query,
            ("label", "webViewSrc") => &mut self.oddities.address,
            ("label", "displayRelations") => &mut self.oddities.shown_relations,
            ("label", "hideRelations") => &mut self.oddities.hidden_relations,
            ("relation", "renderNote") => &mut self.oddities.renders,
            _ => return Ok(()),
        };
        if kept.is_none()
            && let Some(value) = value
        {
            budget.text(&value)?;
            *kept = Some(value.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_labels_are_known() {
        assert!(SYSTEM_LABELS.is_sorted());
        for name in [
            "archived",
            "widget",
            "iconClass",
            "yearNote",
            "shareRoot",
            "reminderTime",
        ] {
            assert!(is_system_label(name), "{name}");
        }
        for name in ["idea", "Archived", "share", "shared", "reminder"] {
            assert!(!is_system_label(name), "{name}");
        }
    }
}
