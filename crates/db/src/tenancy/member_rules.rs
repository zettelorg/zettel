//! Who may change whose role. Without a database, so that a test can go through every combination.

use zettel_api::{ApiErrorCode, WorkspaceRole};

use crate::{Authority, Refusal};

/// Whether the workspace has an owner with an enabled account besides the member who is changed.
/// The others do not count: they cannot sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OtherOwners {
    None,
    Some,
}

/// Why a change of role is allowed, which decides how it is logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Permit {
    Ordinary,
    /// An admin appoints an owner, because no owner can sign in.
    Recovery,
}

/// Who is removed, as seen by whoever does it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Removed {
    Oneself,
    SomeoneElse,
}

const LAST_OWNER: Refusal = Refusal::new(
    ApiErrorCode::LastOwner,
    "the workspace needs another owner whose account is enabled",
);

/// Whether someone who acts with the role `actor` may turn a member with the role `from` into `to`.
///
/// Only an owner appoints and demotes owners, except to recover a workspace. Both take a person at a
/// browser: `actor` of an API token is never an owner, and a token cannot recover either.
pub(super) fn role_change(
    (actor, authority): (WorkspaceRole, Authority),
    from: WorkspaceRole,
    to: WorkspaceRole,
    others: OtherOwners,
) -> Result<Permit, Refusal> {
    use WorkspaceRole::{Admin, Owner};
    if actor < Admin {
        return Err(Refusal::ROLE_TOO_LOW);
    }
    if from != Owner && to != Owner {
        return Ok(Permit::Ordinary);
    }
    if authority != Authority::Session {
        return Err(Refusal::TOKEN_TOO_WEAK);
    }
    let appoints = from != Owner;
    match (actor == Owner, others) {
        (true, OtherOwners::None) if to != Owner => Err(LAST_OWNER),
        (true, OtherOwners::None | OtherOwners::Some) => Ok(Permit::Ordinary),
        (false, OtherOwners::None) if appoints => Ok(Permit::Recovery),
        (false, OtherOwners::None | OtherOwners::Some) => Err(Refusal::ROLE_TOO_LOW),
    }
}

/// Whether someone who acts with the role `actor` may remove a member with the role `target`.
pub(super) fn removal(
    actor: WorkspaceRole,
    who: Removed,
    target: WorkspaceRole,
    others: OtherOwners,
) -> Result<(), Refusal> {
    let allowed = match who {
        Removed::Oneself => true,
        Removed::SomeoneElse => actor >= WorkspaceRole::Admin && actor >= target,
    };
    if !allowed {
        return Err(Refusal::ROLE_TOO_LOW);
    }
    if target == WorkspaceRole::Owner && others == OtherOwners::None {
        return Err(LAST_OWNER);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use zettel_api::TokenScope;

    use super::*;

    const ROLES: &[WorkspaceRole] = WorkspaceRole::ALL;

    /// Every actor, role before and role after, as one line per actor and role before. The columns
    /// are the roles after: guest, member, admin, owner.
    fn table(authority: Authority, others: OtherOwners) -> Vec<String> {
        let cell = |actor, from, to| match role_change((actor, authority), from, to, others) {
            Ok(Permit::Ordinary) => 'y',
            Ok(Permit::Recovery) => 'R',
            Err(LAST_OWNER) => 'L',
            Err(Refusal::TOKEN_TOO_WEAK) => 't',
            Err(_) => '-',
        };
        let line = |actor: WorkspaceRole, from: WorkspaceRole| {
            let cells: String = ROLES.iter().map(|to| cell(actor, from, *to)).collect();
            format!("{} {} {cells}", actor.as_str(), from.as_str())
        };
        let lines = ROLES.iter().rev().copied();
        lines
            .flat_map(|actor| ROLES.iter().map(move |from| line(actor, *from)))
            .collect()
    }

    /// The lines of the two roles that decide nothing.
    fn below_admin() -> Vec<String> {
        [WorkspaceRole::Member, WorkspaceRole::Guest]
            .iter()
            .flat_map(|actor| {
                ROLES
                    .iter()
                    .map(|from| format!("{} {} ----", actor.as_str(), from.as_str()))
            })
            .collect()
    }

    fn assert_table(authority: Authority, others: OtherOwners, decisive: [&str; 8]) {
        let mut expected = decisive.map(str::to_owned).to_vec();
        expected.extend(below_admin());
        assert_eq!(
            table(authority, others),
            expected,
            "{authority:?} {others:?}"
        );
    }

    #[test]
    fn roles_are_changed_by_admins_and_owners_by_owners() {
        let decisive = [
            "owner guest yyyy",
            "owner member yyyy",
            "owner admin yyyy",
            "owner owner yyyy",
            "admin guest yyy-",
            "admin member yyy-",
            "admin admin yyy-",
            "admin owner ----",
        ];
        assert_table(Authority::Session, OtherOwners::Some, decisive);
    }

    #[test]
    fn without_another_owner_the_last_one_stays_and_an_admin_may_appoint_one() {
        let decisive = [
            "owner guest yyyy",
            "owner member yyyy",
            "owner admin yyyy",
            "owner owner LLLy",
            "admin guest yyyR",
            "admin member yyyR",
            "admin admin yyyR",
            "admin owner ----",
        ];
        assert_table(Authority::Session, OtherOwners::None, decisive);
    }

    #[test]
    fn a_token_never_decides_about_owners() {
        let decisive = [
            "owner guest yyyt",
            "owner member yyyt",
            "owner admin yyyt",
            "owner owner tttt",
            "admin guest yyyt",
            "admin member yyyt",
            "admin admin yyyt",
            "admin owner tttt",
        ];
        let token = Authority::Token(TokenScope::Admin);
        for others in [OtherOwners::None, OtherOwners::Some] {
            assert_table(token, others, decisive);
        }
    }

    #[test]
    fn everyone_may_leave_but_the_last_owner() {
        use WorkspaceRole::Owner;
        for role in ROLES {
            for others in [OtherOwners::None, OtherOwners::Some] {
                let left = removal(*role, Removed::Oneself, *role, others);
                let is_last = *role == Owner && others == OtherOwners::None;
                let expected = if is_last { Err(LAST_OWNER) } else { Ok(()) };
                assert_eq!(left, expected, "{role:?} {others:?}");
            }
        }
    }

    #[test]
    fn admins_remove_people_and_owners_remove_owners() {
        for actor in ROLES {
            let removed: String = ROLES
                .iter()
                .map(|target| {
                    let removed = removal(*actor, Removed::SomeoneElse, *target, OtherOwners::Some);
                    if removed.is_ok() { 'y' } else { '-' }
                })
                .collect();
            let expected = match actor {
                WorkspaceRole::Guest | WorkspaceRole::Member => "----",
                WorkspaceRole::Admin => "yyy-",
                WorkspaceRole::Owner => "yyyy",
            };
            assert_eq!(removed, expected, "{actor:?}");
        }
    }
}
