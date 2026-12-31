//! Messages, as messenger.ndexr.io built it and Cove now runs it (operator,
//! 2026-12-02: messenger "integrated inside cove"). What the Messages UI
//! (ui/messenger) may ask Cove's server (host/messenger), and what comes back.
//! Carried over from messenger.ndexr.io's src/api.rs.
//!
//! Originally: What the UI may ask the server, and what comes back. Shared by both ends:
//! a new question is one variant of `Query` here, one arm in server.rs and one
//! control in the screen that asks it.
//!
//! People are named by their ndexr username, never by email (an admin also
//! sees emails, as in Cove's Messages). A chat is a username, or `#<id>` for a
//! group: the same key Cove's Messages uses, over the same tables.

// MAX_BODY and Done::ok are the server's; the browser build compiles this file without them.

use serde::{Deserialize, Serialize};

/// Longest message body kept, in characters (Cove's clip is the same).
pub const MAX_BODY: usize = 4000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "q", rename_all = "snake_case")]
pub enum Query {
    /// Everything the Chats and People tabs show, with `chat`'s thread open
    /// ("" for none). Also stamps the viewer as here.
    Inbox { chat: String },
    /// Accounts whose username contains `text`.
    Find { text: String },
    /// Send `body` to `chat` (a username or `#<id>`).
    Send { chat: String, body: String },
    /// Send a file to `chat`: a photo, a voice message, audio, video or any
    /// document, as WhatsApp does (operator, 2026-12-13). `data` is base64 (a
    /// data URL's too); `caption`, when given, follows it as a text message.
    SendFile { chat: String, name: String, data: String, caption: String },
    /// A file sent in a chat (`Message.kind == "file"`), for its sender, the
    /// person it went to, or the members of the group it went to.
    File { id: i64 },
    /// Start a group with the viewer in it.
    GroupNew { name: String },
    /// Invite a username into a group the viewer is in.
    GroupInvite { id: i64, who: String },
    /// Accept or decline an invitation.
    GroupJoin { id: i64, accept: bool },
    /// Referrals to or from the domains the viewer holds; an admin's `all`
    /// shows every one.
    Referrals { all: bool },
    /// Move a referral to a status, with what was done. Holders of its
    /// target domain, and admins.
    Resolve { id: i64, status: String, resolution: String },
    /// Requests (the platform's `complaints`): the viewer's own; an admin's
    /// `all` shows everyone's.
    Requests { all: bool },
    /// File a request about `domain`, as the platform's Request button does:
    /// the operator is texted and it lands in the site's thread.
    RequestNew { domain: String, what: String, trying: String, blocked: bool },
    /// Write on a request's thread: its sender, or an admin (whose answer
    /// moves an open request to working).
    RequestPost { id: i64, body: String },
    /// Move a request: an admin to any status; its sender to resolved or open.
    RequestStatus { id: i64, status: String },
    /// The sender has read their request's thread.
    RequestSeen { id: i64 },
    /// An admin's Fix in exec: the exec agent works on the request in Cove,
    /// on its site's thread, and its result is posted to the request's thread
    /// as the team's update (operator, 2026-12-10: "this should end in an
    /// update inside the requests to the ndexr team section, absolute not a
    /// redirect to the old site").
    RequestFix { id: i64 },
    /// An admin's Approve on a request Cove can carry out itself, with no
    /// agent: a "register a domain" one is bought and set up
    /// (host/registrar.rs register), the sender told, and the request closed
    /// (operator, 2026-12-17: "approve immediately ... if approved
    /// automatically do it (no agent in the approval process at all)").
    RequestApprove { id: i64 },
    /// The profile pictures of these usernames (at most `PICTURES_MAX`), for
    /// those the viewer may see.
    Pictures { who: Vec<String> },
    /// The viewer's own picture, from any image file (base64).
    PictureChoose { data: String },
    /// Drop the picture they chose: back to Google's, or to their initials.
    PictureDrop { google: bool },
}

/// Most pictures one question asks for.
pub const PICTURES_MAX: usize = 40;
/// Largest file taken as a profile picture.
pub const PICTURE_MAX: usize = 15 << 20;

/// Where a profile picture comes from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PictureFrom {
    /// The person chose it in Cove.
    Chosen,
    /// Google's, from their sign-in.
    Google,
    /// None: Cove draws their initials.
    #[default]
    Initials,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Picture {
    pub who: String,
    /// A square JPEG, base64; "" for initials.
    pub data: String,
    pub from: PictureFrom,
    /// The viewer's own only: Google has one to go back to.
    pub google: bool,
}

/// Whether Cove can carry out request `trying` on an admin's yes alone.
pub fn approvable(trying: &str) -> bool {
    trying == crate::api::REGISTER_TRYING
}

/// An answer that says yes: "approved", "approve", "yes", a thumbs-up (any case,
/// trailing stop or ! allowed). Sent on an approvable request, it approves.
pub fn says_yes(body: &str) -> bool {
    let b = body.trim().trim_end_matches(['.', '!']).trim().to_lowercase();
    matches!(b.as_str(), "approve" | "approved" | "yes" | "yes, approved" | "\u{1F44D}" | "go ahead" | "buy it")
}

/// One person in the list.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub username: String,
    /// Their email: filled for an admin viewer only.
    pub email: String,
    /// Seen in the last two minutes, here or in Cove.
    pub live: bool,
    pub admin: bool,
    pub unread: i64,
    pub last: String,
    pub last_at: String,
    /// When they were last here (UTC, "YYYY-MM-DD HH:MM"), "" when never.
    #[serde(default)]
    pub seen: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    /// The viewer is a member (else invited).
    pub member: bool,
    pub members: Vec<String>,
    pub last: String,
    pub last_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub id: i64,
    pub who: String,
    pub mine: bool,
    /// text, file or site (Cove's kinds); a file's body is its name.
    pub kind: String,
    pub body: String,
    pub at: String,
    pub read: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Inbox {
    /// The viewer's username; "" when the account has none yet.
    pub me: String,
    pub admin: bool,
    pub people: Vec<Person>,
    pub groups: Vec<Group>,
    pub chat: Vec<Message>,
    /// The server's clock, UTC "YYYY-MM-DD HH:MM": what Today and Yesterday are measured from.
    #[serde(default)]
    pub now: String,
    /// The Requests badge: for an admin, requests waiting on an answer; for
    /// anyone else, their own requests with an answer they have not read.
    #[serde(default)]
    pub requests: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Referral {
    pub id: i64,
    pub from_domain: String,
    pub to_domain: String,
    pub ask: String,
    pub why: String,
    pub evidence: String,
    pub severity: String,
    pub status: String,
    pub resolution: String,
    pub created_by: String,
    pub created_at: String,
    /// The viewer may change its status.
    pub mine: bool,
}

pub const STATUSES: [&str; 4] = ["open", "accepted", "done", "declined"];

/// A request's statuses, in the order it moves through them (complaints.r STATUSES).
pub const REQUEST_STATUSES: [&str; 4] = ["open", "working", "resolved", "wontfix"];

/// One request (a `complaints` row) and its thread.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub id: i64,
    /// Who sent it, by username.
    pub who: String,
    /// Admins only: their email, the page they were on, where their uploads are.
    pub email: String,
    pub page_url: String,
    pub upload_dir: String,
    pub domain: String,
    /// What they asked for, and what they were trying to do.
    pub what: String,
    pub trying: String,
    pub status: String,
    /// normal, or blocked.
    pub urgency: String,
    pub created: String,
    pub n_uploads: i32,
    /// The viewer sent it.
    pub mine: bool,
    /// For its sender: an answer they have not read. For an admin: it waits on the team.
    pub unread: bool,
    pub messages: Vec<RequestMsg>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RequestMsg {
    pub who: String,
    /// message, or status (body names the new status).
    pub kind: String,
    pub body: String,
    pub at: String,
    pub mine: bool,
    /// Written by the ndexr team rather than the request's sender.
    pub team: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Requests {
    pub admin: bool,
    pub requests: Vec<Request>,
    /// What a new request can be about: Cove, and the sites the viewer holds.
    pub domains: Vec<String>,
}

/// A write's answer.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Done {
    pub ok: bool,
    pub msg: String,
}

impl Done {
    pub fn ok(msg: impl Into<String>) -> Self {
        Done { ok: true, msg: msg.into() }
    }
}

#[cfg(test)]
mod approve_tests {
    #[test]
    fn a_plain_yes_approves_and_a_sentence_does_not() {
        use super::{approvable, says_yes};
        for y in ["approved", "Approved.", " approve ", "YES!", "\u{1F44D}", "buy it"] {
            assert!(says_yes(y), "{y}");
        }
        for n in ["approved, but ask them first", "not approved", "", "yes but later"] {
            assert!(!says_yes(n), "{n}");
        }
        assert!(approvable(crate::api::REGISTER_TRYING) && !approvable("fix a bug"));
    }
}
