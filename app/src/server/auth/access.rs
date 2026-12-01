//! Who may open a project at its own name. The levels are the platform's
//! (domain_registry.access_level public / login / owner / admin, and site
//! passwords), named as a person reads them, and set in the project's
//! `.cove/app.env`:
//!
//!   APP_ACCESS=public      anyone
//!   APP_ACCESS=signed_in   anyone signed in to this box (`login` is the
//!                          platform's word for it and means the same)
//!   APP_ACCESS=owner       its owner, the people it is shared with to work
//!                          on, and admins - what a project that says nothing
//!                          has always been (multiuser may_open, step 1)
//!   APP_ACCESS=admin       members of `admin-groups` (and `admin-users`)
//!   APP_ACCESS=password    whoever has the page password (Query::SitePassword
//!                          sets it), and everyone `owner` lets in
//!
//! APP_PUBLIC=1 stays the way to say public when APP_ACCESS is not set. A
//! value that is not one of these reads as `owner`: a typo never opens a
//! project wider than its owner meant.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    Public,
    SignedIn,
    #[default]
    Owner,
    Admin,
    Password,
}

impl Access {
    pub fn parse(s: &str) -> Option<Access> {
        Some(match s.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "public" => Access::Public,
            "signed_in" | "signed-in" | "login" => Access::SignedIn,
            "owner" => Access::Owner,
            "admin" => Access::Admin,
            "password" => Access::Password,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Access::Public => "public",
            Access::SignedIn => "signed_in",
            Access::Owner => "owner",
            Access::Admin => "admin",
            Access::Password => "password",
        }
    }

    /// A project's level from its app.env values (`get` reads one key).
    pub fn of_env(get: impl Fn(&str) -> Option<String>) -> Access {
        match get("APP_ACCESS").filter(|v| !v.trim().is_empty()) {
            Some(v) => Access::parse(&v).unwrap_or(Access::Owner),
            None if get("APP_PUBLIC").as_deref().map(str::trim) == Some("1") => Access::Public,
            None => Access::Owner,
        }
    }
}

/// What is known about the person asking.
#[derive(Clone, Copy, Debug, Default)]
pub struct Viewer {
    /// Signed in to this box (a session, or the front proxy naming them).
    pub signed_in: bool,
    pub admin: bool,
    /// The project's owner, or someone it is shared with to work on.
    pub owns: bool,
    /// Holds a valid page-password cookie for this name.
    pub password_ok: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Nobody is signed in: sign in, then come back.
    SignIn,
    /// Signed in, but not as someone this project lets in.
    Refuse,
    /// The page password's form.
    AskPassword,
}

pub fn decide(level: Access, v: &Viewer) -> Decision {
    let insider = v.signed_in && (v.owns || v.admin);
    match level {
        Access::Public => Decision::Allow,
        Access::SignedIn if v.signed_in => Decision::Allow,
        Access::Owner if insider => Decision::Allow,
        Access::Admin if v.signed_in && v.admin => Decision::Allow,
        Access::Password if v.password_ok || insider => Decision::Allow,
        Access::Password => Decision::AskPassword,
        _ if !v.signed_in => Decision::SignIn,
        _ => Decision::Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decision::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn levels_from_app_env() {
        assert_eq!(Access::of_env(env(&[])), Access::Owner);
        assert_eq!(Access::of_env(env(&[("APP_PUBLIC", "1")])), Access::Public);
        assert_eq!(Access::of_env(env(&[("APP_PUBLIC", "0")])), Access::Owner);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "signed_in")])), Access::SignedIn);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "login")])), Access::SignedIn);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "\"admin\"")])), Access::Admin);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "password")])), Access::Password);
        // APP_ACCESS wins over APP_PUBLIC; a typo is owner, never public.
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "owner"), ("APP_PUBLIC", "1")])), Access::Owner);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", "pubic"), ("APP_PUBLIC", "1")])), Access::Owner);
        assert_eq!(Access::of_env(env(&[("APP_ACCESS", ""), ("APP_PUBLIC", "1")])), Access::Public);
        for a in [Access::Public, Access::SignedIn, Access::Owner, Access::Admin, Access::Password] {
            assert_eq!(Access::parse(a.as_str()), Some(a));
        }
    }

    /// Every level against everyone who might ask.
    #[test]
    fn the_access_matrix() {
        let anonymous = Viewer::default();
        let other = Viewer { signed_in: true, ..Default::default() };
        let owner = Viewer { signed_in: true, owns: true, ..Default::default() };
        let admin = Viewer { signed_in: true, admin: true, ..Default::default() };
        let pw_anon = Viewer { password_ok: true, ..Default::default() };
        let pw_other = Viewer { signed_in: true, password_ok: true, ..Default::default() };
        // A cookie that claims ownership without a sign-in is no one.
        let forged = Viewer { owns: true, admin: true, ..Default::default() };
        let rows: [(Access, [Decision; 7]); 5] = [
            //                    anonymous    other       owner   admin   pw anon      pw other  forged
            (Access::Public, [Allow, Allow, Allow, Allow, Allow, Allow, Allow]),
            (Access::SignedIn, [SignIn, Allow, Allow, Allow, SignIn, Allow, SignIn]),
            (Access::Owner, [SignIn, Refuse, Allow, Allow, SignIn, Refuse, SignIn]),
            (Access::Admin, [SignIn, Refuse, Refuse, Allow, SignIn, Refuse, SignIn]),
            (Access::Password, [AskPassword, AskPassword, Allow, Allow, Allow, Allow, AskPassword]),
        ];
        for (level, want) in rows {
            for (who, (v, w)) in ["anonymous", "other", "owner", "admin", "pw anon", "pw other", "forged"].iter().zip([anonymous, other, owner, admin, pw_anon, pw_other, forged].iter().zip(want)) {
                assert_eq!(decide(level, v), w, "{level:?} for {who}");
            }
        }
    }
}
