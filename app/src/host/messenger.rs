//! Messages, as messenger.ndexr.io built it, answered by Cove's own server
//! (operator, 2026-12-02: messenger "integrated inside cove", and
//! messenger.ndexr.io then deleted). db.rs, platform.rs and env.rs are
//! messenger's, carried over: the platform's Postgres tables Cove's Messages
//! always used, and the platform's own R for filing and answering requests.
//! The UI is ui/messenger; the contract api/messenger.rs.

pub(crate) mod db;
pub(crate) mod env;
pub(crate) mod platform;

use serde_json::Value;

use crate::api::messenger::Query;

/// One question from the person signed in as `owner`.
pub fn answer(owner: &str, q: &Query) -> Result<Value, String> {
    let email = db::email_for(owner)?;
    let email = email.as_str();
    let v = |r: Result<Value, serde_json::Error>| r.map_err(|e| e.to_string());
    match q {
        Query::Inbox { chat } => v(serde_json::to_value(db::inbox(email, chat)?)),
        Query::Find { text } => v(serde_json::to_value(db::find(email, text)?)),
        Query::Send { chat, body } => v(serde_json::to_value(db::send(email, chat, body)?)),
        Query::GroupNew { name } => v(serde_json::to_value(db::group_new(email, name)?)),
        Query::GroupInvite { id, who } => v(serde_json::to_value(db::group_invite(email, *id, who)?)),
        Query::GroupJoin { id, accept } => v(serde_json::to_value(db::group_join(email, *id, *accept)?)),
        Query::Referrals { all } => v(serde_json::to_value(db::referrals(email, *all)?)),
        Query::Resolve { id, status, resolution } => v(serde_json::to_value(db::resolve(email, *id, status, resolution)?)),
        Query::Requests { all } => v(serde_json::to_value(db::requests(email, *all)?)),
        Query::RequestNew { domain, what, trying, blocked } => v(serde_json::to_value(db::request_new(email, domain, what, trying, *blocked)?)),
        Query::RequestPost { id, body } => v(serde_json::to_value(db::request_post(email, *id, body)?)),
        Query::RequestStatus { id, status } => v(serde_json::to_value(db::request_status(email, *id, status)?)),
        Query::RequestSeen { id } => v(serde_json::to_value(db::request_seen(email, *id)?)),
    }
}
