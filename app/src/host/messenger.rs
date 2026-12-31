//! Messages, as messenger.ndexr.io built it, answered by Cove's own server
//! (operator, 2026-12-02: messenger "integrated inside cove", and
//! messenger.ndexr.io then deleted). db.rs, platform.rs and env.rs are
//! messenger's, carried over: the platform's Postgres tables Cove's Messages
//! always used, and the platform's own R for filing and answering requests.
//! The UI is ui/messenger; the contract api/messenger.rs.

pub(crate) mod db;
pub(crate) mod env;
pub(crate) mod picture;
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
        Query::SendFile { chat, name, data, caption } => v(serde_json::to_value(db::send_file(email, chat, name, data, caption)?)),
        Query::File { id } => v(serde_json::to_value(db::file(email, *id)?)),
        Query::GroupNew { name } => v(serde_json::to_value(db::group_new(email, name)?)),
        Query::GroupInvite { id, who } => v(serde_json::to_value(db::group_invite(email, *id, who)?)),
        Query::GroupJoin { id, accept } => v(serde_json::to_value(db::group_join(email, *id, *accept)?)),
        Query::Referrals { all } => v(serde_json::to_value(db::referrals(email, *all)?)),
        Query::Resolve { id, status, resolution } => v(serde_json::to_value(db::resolve(email, *id, status, resolution)?)),
        Query::Requests { all } => v(serde_json::to_value(db::requests(email, *all)?)),
        Query::RequestNew { domain, what, trying, blocked } => v(serde_json::to_value(db::request_new(email, domain, what, trying, *blocked)?)),
        Query::RequestPost { id, body } => {
            let posted = db::request_post(email, *id, body)?;
            // An admin's "approved" on a request Cove can carry out is the
            // Approve button, typed: it is done, with no agent.
            if crate::api::messenger::says_yes(body) {
                if let Some(d) = approve_if_approvable(owner, *id) {
                    return v(serde_json::to_value(d));
                }
            }
            v(serde_json::to_value(posted))
        }
        Query::RequestApprove { id } => v(serde_json::to_value(approve(owner, *id))),
        Query::RequestStatus { id, status } => v(serde_json::to_value(db::request_status(email, *id, status)?)),
        Query::RequestSeen { id } => v(serde_json::to_value(db::request_seen(email, *id)?)),
        Query::Pictures { who } => v(serde_json::to_value(picture::pictures(email, who)?)),
        Query::PictureChoose { data } => v(serde_json::to_value(picture::choose(email, data)?)),
        Query::PictureDrop { google } => v(serde_json::to_value(picture::drop_choice(email, *google)?)),
        Query::RequestFix { id } => v(serde_json::to_value(fix(owner, email, *id)?)),
    }
}

/// Approve request `id` and carry it out: only a "register a domain" request
/// can be, today (registrar.rs register checks the viewer is an admin, the
/// request's kind and that it is still open, buys, sets up, answers the
/// sender and closes it).
fn approve(owner: &str, id: i64) -> crate::api::messenger::Done {
    match crate::host::registrar::register(owner, id) {
        Ok(name) => crate::api::messenger::Done::ok(format!("Approved: {name} is being bought and set up, and they have been told.")),
        Err(e) => crate::api::messenger::Done { ok: false, msg: e },
    }
}

/// `approve`, when request `id` is one Cove carries out and the viewer an
/// admin; None leaves a "yes" an ordinary message.
fn approve_if_approvable(owner: &str, id: i64) -> Option<crate::api::messenger::Done> {
    let r = crate::host::messages::request_for_approval(owner, id).ok()?;
    let open = !matches!(r["status"].as_str(), Some("resolved" | "wontfix"));
    (r["admin"].as_bool() == Some(true) && open && crate::api::messenger::approvable(r["trying"].as_str().unwrap_or_default())).then(|| approve(owner, id))
}

/// The model a Fix in exec runs on: the exec thread's own.
const FIX_MODEL: &str = "sub-opus";
/// How long a fix may run before its watcher gives up on posting the result.
const FIX_LIMIT: std::time::Duration = std::time::Duration::from_secs(4 * 3600);

/// Fix in exec, inside Cove: the request becomes an Auto turn on its site's
/// thread, a note in the request's thread says so, and when the turn ends its
/// last message goes to the request's thread as the team's update. Before
/// 2026-12-10 the button was a link to exec.ndexr.io, the old R site.
fn fix(owner: &str, email: &str, id: i64) -> Result<crate::api::messenger::Done, String> {
    let r = db::request_for_fix(email, id)?;
    let mut prompt = format!(
        "Request #{id} to the ndexr team, from {who}, about {domain}:\n\n{what}\n",
        who = r.who,
        domain = r.domain,
        what = r.what.trim()
    );
    if !r.trying.trim().is_empty() {
        prompt.push_str(&format!("\nThey were trying to: {}\n", r.trying.trim()));
    }
    if !r.page_url.is_empty() {
        prompt.push_str(&format!("Page they were on: {}\n", r.page_url));
    }
    if !r.upload_dir.is_empty() {
        prompt.push_str(&format!("Files they attached: {} (read them)\n", r.upload_dir));
    }
    prompt.push_str(
        "\nFix it, and check the fix where they would see it. End with a short update for the person who asked: \
         what was wrong, what you changed, and anything they need to do. Cove posts that last message to the request's \
         thread as the ndexr team's answer, so write it to them.",
    );
    let run = crate::host::agent_run_as(owner, &r.domain, &prompt, FIX_MODEL, None, Some("build"))?;
    platform::update(id, "working", &format!("The ndexr team started fixing this in exec, on {}'s thread. The result will be posted here when it finishes.", r.domain), email)?;
    let (email, domain) = (email.to_owned(), r.domain.clone());
    std::thread::spawn(move || finish(id, &run, &email, &domain));
    Ok(crate::api::messenger::Done::ok(format!("Exec is fixing #{id} on {}'s thread. Its result will be posted in this request when it finishes.", r.domain)))
}

/// Waits for the fix's run to end and posts what it said last to request
/// `id`'s thread as the team's update.
fn finish(id: i64, run: &str, email: &str, domain: &str) {
    let reply = match watch(run) {
        Ok(text) if !text.trim().is_empty() => text,
        Ok(_) => format!("Exec finished the fix on {domain}'s thread without a closing message. The team will follow up here."),
        Err(e) => format!("Exec's fix on {domain}'s thread did not finish: {e}. The team will follow up here."),
    };
    if let Err(e) = platform::update(id, "", &reply, email) {
        eprintln!("request #{id}: the fix's result could not be posted: {e}");
    }
}

/// Follows run `id` to its end; its last message (the text after its last
/// tool call), or the error it ended on.
fn watch(id: &str) -> Result<String, String> {
    let t0 = std::time::Instant::now();
    let (mut offset, mut last, mut fresh) = (0u64, String::new(), true);
    loop {
        let c = crate::host::agent_poll(id, offset)?;
        offset = c.offset;
        absorb(&c.events, &mut last, &mut fresh)?;
        if c.done {
            return Ok(last);
        }
        if t0.elapsed() > FIX_LIMIT {
            return Err(format!("still running after {} hours", FIX_LIMIT.as_secs() / 3600));
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}

/// A run's events into its last message: text after a tool call starts it
/// over, so what is left at the end is what the agent said last.
fn absorb(events: &[crate::api::AgentEvent], last: &mut String, fresh: &mut bool) -> Result<(), String> {
    for e in events {
        match e.kind.as_str() {
            "text" => {
                if *fresh {
                    last.clear();
                    *fresh = false;
                }
                if !last.is_empty() {
                    last.push_str("\n\n");
                }
                last.push_str(e.text.trim());
            }
            "tool" => *fresh = true,
            "error" => return Err(e.text.clone()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::AgentEvent;

    fn ev(kind: &str, text: &str) -> AgentEvent {
        AgentEvent { kind: kind.into(), text: text.into() }
    }

    #[test]
    fn the_update_is_what_the_agent_said_last() {
        let (mut last, mut fresh) = (String::new(), true);
        absorb(&[ev("text", "Looking."), ev("tool", "Read"), ev("text", "Fixed the link.")], &mut last, &mut fresh).unwrap();
        // Polls arrive in pieces: a second text with no tool between joins it.
        absorb(&[ev("text", "Reload the page.")], &mut last, &mut fresh).unwrap();
        assert_eq!(last, "Fixed the link.\n\nReload the page.");
        assert!(absorb(&[ev("error", "the run failed")], &mut last, &mut fresh).is_err());
    }

    /// A fix's result reaching the request, live: a throwaway request on
    /// testappb.ndexr.io (inserted directly, so no text message goes out),
    /// a run that has finished, `finish`, then the request's thread read
    /// back and the rows deleted. The launch is agent_run_as, the agent
    /// pane's own; from a test shell host.r's 10 s spawn wait kills it on a
    /// loaded box, so it is not part of this.
    /// FIX_RUN=<finished run id> cargo test fix_posts_its_result_live -- --ignored
    #[test]
    #[ignore]
    fn fix_posts_its_result_live() {
        let run = std::env::var("FIX_RUN").expect("FIX_RUN: a finished run id");
        let want = watch(&run).expect("the run's last message");
        let id: i64 = db::test_sql_one(
            "insert into complaints (email, domain, what_sucks, trying_to) values ('drennanfreddy@gmail.com', 'testappb.ndexr.io', \
             'Live test of Fix in exec: throwaway.', 'testing Cove') returning id",
        );
        finish(id, &run, "drennanfreddy@gmail.com", "testappb.ndexr.io");
        let thread = db::test_sql_rows(&format!("select kind || ': ' || body from request_messages where complaint_id = {id} order by created_at"));
        db::test_sql_rows(&format!("delete from request_messages where complaint_id = {id}"));
        db::test_sql_rows(&format!("delete from complaints where id = {id}"));
        eprintln!("{thread:#?}");
        assert!(thread.iter().any(|m| m == &format!("message: {want}")), "the run's last message is the update: {thread:?}");
    }
}
