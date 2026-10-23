//! Tenant roles and what each may do. Shared by the server, which
//! enforces them, and the studio, which hides what a role can't do.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------

/// A member's role within a tenant, from most to least privileged.
///
/// The derived ordering follows declaration order, so a *smaller* role is a
/// *more* privileged one (`Owner < Viewer`). The server relies on that when
/// deciding who may grant what, so reordering or inserting variants changes
/// permissions. The lowercase names are stored in `memberships.role` and
/// sent over the API; they are permanent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Author,
    Reviewer,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Author => "author",
            Role::Reviewer => "reviewer",
            Role::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "author" => Role::Author,
            "reviewer" => Role::Reviewer,
            "viewer" => Role::Viewer,
            _ => return None,
        })
    }

    pub fn allows(self, p: Permission) -> bool {
        use Permission::*;
        match self {
            Role::Owner => true,
            Role::Admin => p != ManageBilling,
            Role::Author => matches!(p, ViewCourses | EditCourses | CreateCourses | UploadAssets | Publish | Comment),
            Role::Reviewer => matches!(p, ViewCourses | Comment),
            Role::Viewer => p == ViewCourses,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    ViewCourses,
    CreateCourses,
    EditCourses,
    DeleteCourses,
    UploadAssets,
    Publish,
    Comment,
    ManageMembers,
    ManageBranding,
    ManageBilling,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_order_from_most_to_least_privileged() {
        assert!(Role::Owner < Role::Admin && Role::Admin < Role::Author);
        assert!(Role::Author < Role::Reviewer && Role::Reviewer < Role::Viewer);
    }

    #[test]
    fn role_permissions() {
        assert!(Role::Owner.allows(Permission::ManageBilling));
        assert!(!Role::Admin.allows(Permission::ManageBilling));
        assert!(Role::Admin.allows(Permission::ManageMembers));
        assert!(Role::Author.allows(Permission::EditCourses));
        assert!(!Role::Author.allows(Permission::DeleteCourses));
        assert!(Role::Reviewer.allows(Permission::Comment));
        assert!(!Role::Reviewer.allows(Permission::EditCourses));
        assert!(!Role::Viewer.allows(Permission::Comment));
        for r in [Role::Owner, Role::Admin, Role::Author, Role::Reviewer, Role::Viewer] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
            assert!(r.allows(Permission::ViewCourses));
        }
    }
}
