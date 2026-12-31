//! Every read and write, over the platform's own tables. Nothing here is new
//! storage: Cove's Messages reads and writes the same rows
//! (cove.ndexr.io app/src/host/messages.rs), so a message sent here shows in
//! Cove and one sent in Cove shows here.
//!
//!   user_presence          who is here: stamped on every Inbox, "live" = 2 minutes
//!   direct_messages        person to person (to_group null) and group chat
//!   people_groups,
//!   people_group_members   groups and who is in them
//!   connections            accepted ones keep a person in the list
//!   domain_referrals       cross-site referrals (`ndexr refer`)
//!   complaints,
//!   request_messages       requests and their threads (platform.rs files and answers them)
//!   ndexr_users, admin_users, domain_registry, user_domains   who is who
//!
//! The rules are Cove's: everyone with an account can find and write to
//! everyone, by username; an email is shown to admins only.

use std::sync::Mutex;

use postgres::{Client, NoTls, Row};

use crate::api::messenger::{Done, Group, Inbox, Message, Person, Referral, Request, RequestMsg, Requests, MAX_BODY, REQUEST_STATUSES, STATUSES};

// ── Connection ────────────────────────────────────────────────────────────────

static CONN: Mutex<Option<Client>> = Mutex::new(None);

/// Run `f` on the shared connection, connecting when there is none and once
/// more when the one held has dropped.
fn with<T>(f: impl Fn(&mut Client) -> Result<T, postgres::Error>) -> Result<T, String> {
    let mut g = CONN.lock().unwrap_or_else(|p| p.into_inner());
    for attempt in 0..2 {
        if g.is_none() {
            *g = Some(Client::connect(&super::env::pg_config(), NoTls).map_err(|e| format!("database: {e}"))?);
        }
        match f(g.as_mut().expect("connected")) {
            Ok(v) => return Ok(v),
            Err(e) if attempt == 0 && g.as_ref().is_some_and(Client::is_closed) => {
                eprintln!("database connection dropped, reconnecting: {e}");
                *g = None;
            }
            Err(e) => return Err(e.as_db_error().map_or_else(|| e.to_string(), |d| d.message().to_owned())),
        }
    }
    Err("database: no connection".into())
}

// ── Who ───────────────────────────────────────────────────────────────────────

/// A person's shown name: their username, else (to an admin) their email, else "someone".
const NAME: &str = "coalesce((select nullif(nu.username, '') from ndexr_users nu where lower(nu.email) = lower(EMAIL) limit 1), \
                    case when $2 then EMAIL else 'someone' end)";

fn name(col: &str) -> String {
    NAME.replace("EMAIL", col)
}

/// A message as its chat's preview line: a file by what it is, as WhatsApp's
/// list says "Photo" or "Voice message" (media.rs names them the same way).
const STAMP: &str = "case kind when 'file' then case \
    when lower(body) ~ '^voice-.*\\.(webm|m4a|ogg|mp4|wav)$' then 'Voice message' \
    when lower(body) ~ '\\.(png|jpe?g|gif|webp|bmp)$' then 'Photo' \
    when lower(body) ~ '\\.(mp4|mov|webm|m4v)$' then 'Video' \
    when lower(body) ~ '\\.(mp3|m4a|ogg|oga|opus|wav|aac|flac)$' then 'Audio · ' || body \
    else 'File · ' || body end \
  when 'site' then 'Site: ' || body else body end";
const AT: &str = "to_char(AT at time zone 'UTC', 'YYYY-MM-DD HH24:MI')";

fn at(col: &str) -> String {
    AT.replace("AT", col)
}

/// The viewer's username ("" without one) and admin flag.
fn me(c: &mut Client, email: &str) -> Result<(String, bool), postgres::Error> {
    let r = c.query_one(
        "select coalesce((select nullif(username, '') from ndexr_users where lower(email) = $1 limit 1), ''), \
                coalesce((select is_admin from admin_users where lower(email) = $1 limit 1), false)",
        &[&email],
    )?;
    Ok((r.get(0), r.get(1)))
}

/// The email behind the signed-in ndexr username `owner` (what Cove's server
/// knows a person by), or an error when there is no such account.
pub fn email_for(owner: &str) -> Result<String, String> {
    let e = with(|c| email_of(c, owner))?;
    if e.is_empty() {
        Err(format!("no ndexr account named {owner}"))
    } else {
        Ok(e)
    }
}

/// The email behind a username, or "".
fn email_of(c: &mut Client, username: &str) -> Result<String, postgres::Error> {
    let r = c.query_opt("select lower(email) from ndexr_users where lower(username) = lower($1) and username <> '' limit 1", &[&username.trim()])?;
    Ok(r.map(|r| r.get(0)).unwrap_or_default())
}

fn is_member(c: &mut Client, group: i64, email: &str) -> Result<bool, postgres::Error> {
    c.query_one("select exists (select 1 from people_group_members where group_id = $1 and lower(email) = $2 and status = 'member')", &[&group, &email]).map(|r| r.get(0))
}

/// A chat key's group id: `#12` -> Some(12).
pub fn group_id(chat: &str) -> Option<i64> {
    chat.trim().strip_prefix('#')?.parse().ok()
}

pub fn clip(body: &str) -> String {
    body.trim().chars().take(MAX_BODY).collect()
}

// ── Inbox ─────────────────────────────────────────────────────────────────────

fn person(r: &Row) -> Person {
    Person {
        username: r.get(0),
        email: r.get(1),
        live: r.get(2),
        admin: r.get(3),
        unread: r.get(4),
        last: r.get(5),
        last_at: r.get(6),
        seen: r.get(7),
    }
}

pub fn inbox(email: &str, chat: &str) -> Result<Inbox, String> {
    with(|c| {
        let (username, admin) = me(c, email)?;
        if !username.is_empty() {
            c.execute(
                "insert into user_presence (email, username, last_seen) values ($1, $2, now()) \
                 on conflict (email) do update set last_seen = now(), username = excluded.username",
                &[&email, &username],
            )?;
        }
        let people = c
            .query(
                &format!(
                    "with talked as (select distinct case when lower(from_email) = $1 then lower(to_email) else lower(from_email) end as email \
                                     from direct_messages where to_group is null and $1 in (lower(from_email), lower(to_email))), \
                          conn as (select case when lower(from_email) = $1 then lower(to_email) else lower(from_email) end as email \
                                   from connections where $1 in (lower(from_email), lower(to_email)) and status = 'accepted'), \
                          folk as (select p.email, p.username, \
                                          case when people_can($1, p.email, 'online') then p.last_seen end as last_seen, \
                                          people_can($1, p.email, 'online') and p.last_seen > now() - interval '2 minutes' as live \
                                   from user_presence p \
                                   where p.email <> $1 and p.username <> '' \
                                     and ((p.last_seen > now() - interval '2 minutes' and people_can($1, p.email, 'find') \
                                           and people_can($1, p.email, 'online')) \
                                          or p.email in (select email from talked) or p.email in (select email from conn))) \
                     select f.username, case when $2 then f.email else '' end, f.live, \
                            coalesce((select a.is_admin from admin_users a where lower(a.email) = f.email limit 1), false), \
                            (select count(*) from direct_messages d where d.to_group is null and lower(d.from_email) = f.email \
                               and lower(d.to_email) = $1 and d.read_at is null), \
                            coalesce(l.last, ''), coalesce({last_at}, ''), coalesce({seen}, '') \
                     from folk f left join lateral ( \
                       select {STAMP} as last, created_at as at from direct_messages d \
                       where d.to_group is null and ((lower(d.from_email) = $1 and lower(d.to_email) = f.email) \
                                                  or (lower(d.to_email) = $1 and lower(d.from_email) = f.email)) \
                       order by d.id desc limit 1) l on true \
                     order by l.at desc nulls last, f.live desc, f.username",
                    last_at = at("l.at"),
                    seen = at("f.last_seen")
                ),
                &[&email, &admin],
            )?
            .iter()
            .map(person)
            .collect();
        let groups = c
            .query(
                &format!(
                    "select g.id, g.name, m.status = 'member', \
                            coalesce((select array_agg({who} order by mm.created_at) from people_group_members mm \
                                      where mm.group_id = g.id and mm.status = 'member'), '{{}}'), \
                            coalesce(l.last, ''), coalesce({last_at}, '') \
                     from people_groups g join people_group_members m on m.group_id = g.id and lower(m.email) = $1 \
                     left join lateral (select {STAMP} as last, created_at as at from direct_messages d \
                                        where d.to_group = g.id and m.status = 'member' order by d.id desc limit 1) l on true \
                     order by l.at desc nulls last, g.name",
                    who = name("mm.email"),
                    last_at = at("l.at")
                ),
                &[&email, &admin],
            )?
            .iter()
            .map(|r| Group { id: r.get(0), name: r.get(1), member: r.get(2), members: r.get(3), last: r.get(4), last_at: r.get(5) })
            .collect();
        let chat = thread(c, email, admin, chat)?;
        let now: String = c.query_one("select to_char(now() at time zone 'UTC', 'YYYY-MM-DD HH24:MI')", &[])?.get(0);
        let requests: i64 = c.query_one(&format!("select {}", BADGE.replace("TEAM_", TEAM)), &[&email, &admin])?.get(0);
        Ok(Inbox { me: username, admin, people, groups, chat, now, requests })
    })
}

/// The open chat, oldest first, its unread marked read; empty when `chat`
/// names no one, or a group the viewer is not in.
fn thread(c: &mut Client, email: &str, admin: bool, chat: &str) -> Result<Vec<Message>, postgres::Error> {
    let cols = format!(
        "select d.id, {who}, lower(d.from_email) = $1, coalesce(d.kind, 'text'), d.body, {created}, d.read_at is not null from direct_messages d",
        who = name("d.from_email"),
        created = at("d.created_at")
    );
    let rows = if let Some(g) = group_id(chat) {
        if !is_member(c, g, email)? {
            return Ok(Vec::new());
        }
        c.query(&format!("{cols} where d.to_group = $3 order by d.id desc limit 200"), &[&email, &admin, &g])?
    } else {
        let them = email_of(c, chat)?;
        if them.is_empty() || them == email {
            return Ok(Vec::new());
        }
        c.execute(
            "update direct_messages set read_at = now() where to_group is null and lower(to_email) = $1 and lower(from_email) = $2 and read_at is null",
            &[&email, &them],
        )?;
        c.query(
            &format!(
                "{cols} where d.to_group is null and ((lower(d.from_email) = $1 and lower(d.to_email) = $3) \
                                                  or (lower(d.to_email) = $1 and lower(d.from_email) = $3)) \
                 order by d.id desc limit 200"
            ),
            &[&email, &admin, &them],
        )?
    };
    let mut out: Vec<Message> = rows
        .iter()
        .map(|r| Message { id: r.get(0), who: r.get(1), mine: r.get(2), kind: r.get(3), body: r.get(4), at: r.get(5), read: r.get(6) })
        .collect();
    out.reverse();
    Ok(out)
}

/// Who sees whom is the platform's one rule, people_can() in
/// src/sql/tables/user_presence.sql (AGENTS-shared.md 7c, operator
/// 2026-12-02): admins see everyone, anyone else whom each person's settings
/// let them. Never a second filter here.
///
/// Accounts whose username contains `text`, best matches first; with no text,
/// everyone (People's "Everyone on ndexr": a person who is not online is
/// otherwise nowhere to be found, 2026-12-02).
pub fn find(email: &str, text: &str) -> Result<Vec<Person>, String> {
    let text = text.trim().to_owned();
    let limit: i64 = if text.is_empty() { 500 } else { 20 };
    with(|c| {
        let (_, admin) = me(c, email)?;
        Ok(c.query(
            "select u.username, case when $2 then lower(u.email) else '' end, \
                    people_can($1, u.email, 'online') and coalesce(p.last_seen > now() - interval '2 minutes', false), \
                    coalesce((select a.is_admin from admin_users a where lower(a.email) = lower(u.email) limit 1), false), 0::bigint, '', '', \
                    case when people_can($1, u.email, 'online') then coalesce(to_char(p.last_seen at time zone 'UTC', 'YYYY-MM-DD HH24:MI'), '') else '' end \
             from ndexr_users u left join user_presence p on p.email = lower(u.email) \
             where u.username <> '' and lower(u.email) <> $1 and position(lower($3) in lower(u.username)) > 0 \
               and people_can($1, u.email, 'find') \
             order by lower(u.username) = lower($3) desc, p.last_seen desc nulls last, u.username limit $4",
            &[&email, &admin, &text, &limit],
        )?
        .iter()
        .map(person)
        .collect())
    })
}

/// One account as a picture is looked up by it.
pub struct Face {
    pub username: String,
    pub email: String,
    /// The address Google gave at their last sign-in with it, or "".
    pub google: String,
}

/// Those of `who` (lower-case usernames) whose picture `email` may see: the
/// people they may find, and those already in their chats and groups.
pub fn faces(email: &str, who: &[String]) -> Result<Vec<Face>, String> {
    with(|c| {
        Ok(c.query(
            "select u.username, lower(u.email), \
                    coalesce((select l.picture from logins l where lower(l.email) = lower(u.email) and l.picture <> '' order by l.time desc limit 1), '') \
             from ndexr_users u \
             where u.username <> '' and lower(u.username) = any($2) \
               and (people_can($1, u.email, 'find') \
                    or exists (select 1 from connections n where n.status = 'accepted' \
                                 and (lower(n.from_email), lower(n.to_email)) in (($1, lower(u.email)), (lower(u.email), $1))) \
                    or exists (select 1 from direct_messages d where d.to_group is null \
                                 and (lower(d.from_email), lower(d.to_email)) in (($1, lower(u.email)), (lower(u.email), $1))) \
                    or exists (select 1 from people_group_members a join people_group_members b on b.group_id = a.group_id \
                                 where lower(a.email) = $1 and lower(b.email) = lower(u.email) and a.status = 'member' and b.status = 'member'))",
            &[&email, &who],
        )?
        .iter()
        .map(|r| Face { username: r.get(0), email: r.get(1), google: r.get(2) })
        .collect())
    })
}

// ── Writes ────────────────────────────────────────────────────────────────────

/// Who `chat` is for a message from `email`: (to_email, to_group), or why
/// it cannot go there.
fn target(c: &mut Client, email: &str, chat: &str) -> Result<Result<(String, Option<i64>), String>, postgres::Error> {
    Ok(match group_id(chat) {
        Some(g) if !is_member(c, g, email)? => Err("you are not in that group".to_owned()),
        Some(g) => Ok((String::new(), Some(g))),
        None => {
            let to = email_of(c, chat)?;
            if to.is_empty() {
                Err(format!("no ndexr account named {chat}"))
            } else if to == email {
                Err("that is you".to_owned())
            } else {
                Ok((to, None))
            }
        }
    })
}

pub fn send(email: &str, chat: &str, body: &str) -> Result<Done, String> {
    let body = clip(body);
    if body.is_empty() {
        return Err("write something first".into());
    }
    with(|c| {
        let (to, group) = match target(c, email, chat)? {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        };
        c.execute("insert into direct_messages (from_email, to_email, body, kind, to_group) values ($1, $2, $3, 'text', $4)", &[&email, &to, &body, &group])?;
        Ok(Ok(Done::ok("")))
    })?
}

/// A file into `chat`, as Cove's Messages has always kept one: a 'file' row
/// named for it, its bytes in the server's Chat files under the row's id
/// (host/messages.rs `files_dir`). A caption follows it as text.
pub fn send_file(email: &str, chat: &str, name: &str, data: &str, caption: &str) -> Result<Done, String> {
    let name = crate::host::messages::file_name(name).ok_or("that file has no usable name")?;
    let bytes = crate::api::b64_decode(data.split_once(";base64,").map_or(data, |(_, b)| b)).ok_or("that file did not arrive whole - send it again")?;
    if bytes.is_empty() {
        return Err(format!("{name} is empty"));
    }
    if bytes.len() > crate::api::DM_FILE_MAX {
        return Err(format!("{name}: files in Chat are up to {} MB", crate::api::DM_FILE_MAX >> 20));
    }
    let dir = crate::host::messages::files_dir()?;
    let caption = clip(caption);
    let size = bytes.len() as i64;
    with(|c| {
        let (to, group) = match target(c, email, chat)? {
            Ok(t) => t,
            Err(e) => return Ok(Err(e)),
        };
        let id: i64 = c
            .query_one(
                "insert into direct_messages (from_email, to_email, body, kind, size, to_group) values ($1, $2, $3, 'file', $4, $5) returning id",
                &[&email, &to, &name, &size, &group],
            )?
            .get(0);
        if let Err(e) = std::fs::write(dir.join(id.to_string()), &bytes) {
            c.execute("delete from direct_messages where id = $1", &[&id])?;
            return Ok(Err(format!("{name} was not stored: {e}")));
        }
        if !caption.is_empty() {
            c.execute("insert into direct_messages (from_email, to_email, body, kind, to_group) values ($1, $2, $3, 'text', $4)", &[&email, &to, &caption, &group])?;
        }
        Ok(Ok(Done::ok("")))
    })?
}

/// A file sent in a chat, for its sender, the person it went to, or a member
/// of the group it went to. Cove's older `dm_file` let group members miss
/// theirs: it asked only for a sender or a recipient.
pub fn file(email: &str, id: i64) -> Result<crate::api::Attachment, String> {
    let name: Option<String> = with(|c| {
        Ok(c.query_opt(
            "select d.body from direct_messages d where d.id = $1 and d.kind = 'file' \
               and (lower(d.from_email) = $2 or lower(d.to_email) = $2 \
                    or exists (select 1 from people_group_members m where m.group_id = d.to_group and lower(m.email) = $2 and m.status = 'member'))",
            &[&id, &email],
        )?
        .map(|r| r.get(0)))
    })?;
    let name = name.ok_or("no such file in your chats")?;
    let bytes = std::fs::read(crate::host::messages::files_dir()?.join(id.to_string())).map_err(|e| format!("{name}: {e}"))?;
    Ok(crate::api::Attachment { name, data: crate::api::b64_encode(&bytes) })
}

pub fn group_new(email: &str, name: &str) -> Result<Done, String> {
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() {
        return Err("give the group a name".into());
    }
    with(|c| {
        let mut t = c.transaction()?;
        let id: i64 = t.query_one("insert into people_groups (name, created_by) values ($1, $2) returning id", &[&name, &email])?.get(0);
        t.execute("insert into people_group_members (group_id, email, status, invited_by) values ($1, $2, 'member', $2)", &[&id, &email])?;
        t.commit()?;
        Ok(Done::ok(format!("Started {name} (#{id}).")))
    })
}

pub fn group_invite(email: &str, id: i64, who: &str) -> Result<Done, String> {
    with(|c| {
        if !is_member(c, id, email)? {
            return Ok(Err("you are not in that group".to_owned()));
        }
        let other = email_of(c, who)?;
        if other.is_empty() {
            return Ok(Err(format!("no ndexr account named {who}")));
        }
        c.execute(
            "insert into people_group_members (group_id, email, status, invited_by) values ($1, $2, 'invited', $3) on conflict do nothing",
            &[&id, &other, &email],
        )?;
        Ok(Ok(Done::ok(format!("Invited {}.", who.trim()))))
    })?
}

pub fn group_join(email: &str, id: i64, accept: bool) -> Result<Done, String> {
    with(|c| {
        if accept {
            c.execute("update people_group_members set status = 'member' where group_id = $1 and lower(email) = $2 and status = 'invited'", &[&id, &email])?;
        } else {
            c.execute("delete from people_group_members where group_id = $1 and lower(email) = $2 and status = 'invited'", &[&id, &email])?;
        }
        Ok(Done::ok(if accept { "Joined." } else { "Declined." }))
    })
}

// ── Referrals ─────────────────────────────────────────────────────────────────

/// The domains the viewer holds: registry owner, or a seat in user_domains.
const HELD: &str = "held as (select domain from domain_registry where lower(owner_email) = $1 \
                    union select domain from user_domains where lower(email) = $1)";

pub fn referrals(email: &str, all: bool) -> Result<Vec<Referral>, String> {
    with(|c| {
        let (_, admin) = me(c, email)?;
        let by = format!("case when position('@' in coalesce(r.created_by, '')) > 0 then {} else coalesce(r.created_by, '') end", name("r.created_by"));
        Ok(c.query(
            &format!(
                "with {HELD} \
                 select r.id, r.from_domain, r.to_domain, r.ask, coalesce(r.why, ''), coalesce(r.evidence, ''), r.severity, r.status, \
                        coalesce(r.resolution, ''), {by}, {created}, $2 or r.to_domain in (select domain from held) \
                 from domain_referrals r \
                 where ($2 and $3) or r.to_domain in (select domain from held) or r.from_domain in (select domain from held) \
                 order by r.status in ('open', 'accepted') desc, r.status = 'open' desc, r.created_at desc limit 300",
                created = at("r.created_at")
            ),
            &[&email, &admin, &all],
        )?
        .iter()
        .map(|r| Referral {
            id: r.get(0),
            from_domain: r.get(1),
            to_domain: r.get(2),
            ask: r.get(3),
            why: r.get(4),
            evidence: r.get(5),
            severity: r.get(6),
            status: r.get(7),
            resolution: r.get(8),
            created_by: r.get(9),
            created_at: r.get(10),
            mine: r.get(11),
        })
        .collect())
    })
}

pub fn resolve(email: &str, id: i64, status: &str, resolution: &str) -> Result<Done, String> {
    if !STATUSES.contains(&status) {
        return Err(format!("{status}: not a referral status"));
    }
    let resolution = clip(resolution);
    with(|c| {
        let (_, admin) = me(c, email)?;
        let n = c.execute(
            &format!(
                "with {HELD} \
                 update domain_referrals set status = $3, resolution = nullif($4, ''), \
                   resolved_at = case when $3 in ('done', 'declined') then now() else null end \
                 where id = $5 and ($2 or to_domain in (select domain from held))"
            ),
            &[&email, &admin, &status, &resolution, &id],
        )?;
        Ok(if n == 1 { Ok(Done::ok(format!("Referral {id}: {status}."))) } else { Err("only the target domain's holders or an admin can change that one".to_owned()) })
    })?
}

// ── Requests ──────────────────────────────────────────────────────────────────
// Cove's rules (host/messages.rs): a person sees their own requests; an admin
// sees everyone's, with who sent them. An admin's message is the team's, even
// on a request they sent themselves.

/// A thread message's author is the team: not the request's sender, an
/// admin, or no person at all ("sms", "ndexr": the operator by text).
const TEAM: &str = "(lower(m.author_email) <> lower(c.email) or position('@' in m.author_email) = 0 \
                    or exists (select 1 from admin_users a where lower(a.email) = lower(m.author_email) and a.is_admin))";

/// The Requests badge ($1 email, $2 admin): open requests whose last word is
/// the sender's, for an admin; their own with an unread answer, for anyone.
const BADGE: &str = "case when $2 then (select count(*) from complaints c where c.status in ('open', 'working') \
                       and coalesce((select lower(m.author_email) = lower(c.email) from request_messages m \
                                     where m.complaint_id = c.id order by m.created_at desc limit 1), true)) \
                     else (select count(*) from complaints c where lower(c.email) = $1 and exists ( \
                       select 1 from request_messages m where m.complaint_id = c.id and TEAM_ \
                         and m.created_at > coalesce(c.thread_seen_at, 'epoch'))) end";

pub fn requests(email: &str, all: bool) -> Result<Requests, String> {
    with(|c| {
        let (_, admin) = me(c, email)?;
        let unread = format!(
            "case when lower(c.email) = $1 then exists (select 1 from request_messages m where m.complaint_id = c.id and {TEAM} \
                                                       and m.created_at > coalesce(c.thread_seen_at, 'epoch')) \
                  else $2 and c.status in ('open', 'working') and coalesce((select lower(m.author_email) = lower(c.email) \
                       from request_messages m where m.complaint_id = c.id order by m.created_at desc limit 1), true) end"
        );
        let rows = c.query(
            &format!(
                "select c.id, {who}, case when $2 then c.email else '' end, case when $2 then coalesce(c.page_url, '') else '' end, \
                        case when $2 then coalesce(c.upload_dir, '') else '' end, c.domain, c.what_sucks, coalesce(c.trying_to, ''), \
                        c.status, c.urgency, {created}, c.n_uploads, lower(c.email) = $1, {unread} \
                 from complaints c where lower(c.email) = $1 or ($2 and $3) \
                 order by c.created_at desc limit 300",
                who = name("c.email"),
                created = at("c.created_at"),
            ),
            &[&email, &admin, &all],
        )?;
        let mut out: Vec<Request> = rows
            .iter()
            .map(|r| Request {
                id: r.get(0),
                who: r.get(1),
                email: r.get(2),
                page_url: r.get(3),
                upload_dir: r.get(4),
                domain: r.get(5),
                what: r.get(6),
                trying: r.get(7),
                status: r.get(8),
                urgency: r.get(9),
                created: r.get(10),
                n_uploads: r.get(11),
                mine: r.get(12),
                unread: r.get(13),
                messages: Vec::new(),
            })
            .collect();
        let ids: Vec<i64> = out.iter().map(|r| r.id).collect();
        // The thread, and for requests answered before threads existed
        // (2026-10-18), the one reply complaints kept.
        let msgs = c.query(
            &format!(
                "select m.complaint_id, case when position('@' in m.author_email) = 0 then 'ndexr' else {who} end, m.kind, m.body, \
                        {mat}, lower(m.author_email) = $1, {TEAM}, m.created_at \
                 from request_messages m join complaints c on c.id = m.complaint_id where m.complaint_id = any($3) \
                 union all \
                 select c.id, 'ndexr', 'message', c.reply, {rat}, false, true, c.replied_at \
                 from complaints c where c.id = any($3) and coalesce(c.reply, '') <> '' \
                   and not exists (select 1 from request_messages m where m.complaint_id = c.id and m.kind = 'message') \
                 order by 8",
                who = name("m.author_email"),
                mat = at("m.created_at"),
                rat = at("coalesce(c.replied_at, c.created_at)"),
            ),
            &[&email, &admin, &ids],
        )?;
        for m in &msgs {
            let id: i64 = m.get(0);
            if let Some(r) = out.iter_mut().find(|r| r.id == id) {
                r.messages.push(RequestMsg { who: m.get(1), kind: m.get(2), body: m.get(3), at: m.get(4), mine: m.get(5), team: m.get(6) });
            }
        }
        let domains: Vec<String> = c
            .query(&format!("with {HELD} select domain from held order by domain"), &[&email])?
            .iter()
            .map(|r| r.get(0))
            .collect();
        let domains = std::iter::once("cove.ndexr.io".to_owned()).chain(domains.into_iter().filter(|d| d != "cove.ndexr.io")).collect();
        Ok(Requests { admin, requests: out, domains })
    })
}

/// A request's sender and status, and whether the viewer is an admin.
fn request_of(c: &mut Client, email: &str, id: i64) -> Result<Option<(String, String, bool)>, postgres::Error> {
    let (_, admin) = me(c, email)?;
    Ok(c.query_opt("select lower(email), status from complaints where id = $1", &[&id])?.map(|r| (r.get(0), r.get(1), admin)))
}

/// What Fix in exec gives the agent: one request, read by an admin.
pub struct FixAsk {
    pub who: String,
    pub domain: String,
    pub what: String,
    pub trying: String,
    pub page_url: String,
    pub upload_dir: String,
}

pub fn request_for_fix(email: &str, id: i64) -> Result<FixAsk, String> {
    with(|c| {
        let (_, admin) = me(c, email)?;
        if !admin {
            return Ok(None);
        }
        Ok(c.query_opt(
            &format!(
                "select {who}, c.domain, c.what_sucks, coalesce(c.trying_to, ''), coalesce(c.page_url, ''), coalesce(c.upload_dir, '') \
                 from complaints c where c.id = $1",
                who = name("c.email")
            ),
            // $2 is NAME's "the viewer is an admin": the sender's email when
            // they have no username.
            &[&id, &admin],
        )?
        .map(|r| Some(FixAsk { who: r.get(0), domain: r.get(1), what: r.get(2), trying: r.get(3), page_url: r.get(4), upload_dir: r.get(5) })))
    })?
    .ok_or_else(|| format!("no request #{id}, or only an admin fixes one in exec"))?
    .ok_or_else(|| "only an admin fixes a request in exec".into())
}

/// A site's address, as a request names it.
pub fn host_ok(h: &str) -> bool {
    let h = h.trim();
    !h.is_empty() && h.len() <= 253 && h.contains('.') && h.split('.').all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

pub fn request_new(email: &str, domain: &str, what: &str, trying: &str, blocked: bool) -> Result<Done, String> {
    let domain = domain.trim().to_ascii_lowercase();
    let (what, trying) = (clip(what), clip(trying));
    if what.is_empty() {
        return Err("say what you need first".into());
    }
    if !host_ok(&domain) {
        return Err(format!("{domain}: not a site's address"));
    }
    // A request lands in its site's thread: about Cove, or a site the sender
    // holds; an admin, about any.
    let allowed = with(|c| {
        let (_, admin) = me(c, email)?;
        Ok(admin
            || domain == "cove.ndexr.io"
            || c.query_one(&format!("with {HELD} select exists (select 1 from held where domain = $2)"), &[&email, &domain])?.get::<_, bool>(0))
    })?;
    if !allowed {
        return Err(format!("requests here are about Cove or a site you hold, and {domain} is not one of yours"));
    }
    let id = super::platform::file(email, &domain, &what, &trying, blocked)?;
    Ok(Done::ok(format!("Request #{id} sent. The ndexr team has been told.")))
}

pub fn request_post(email: &str, id: i64, body: &str) -> Result<Done, String> {
    let body = clip(body);
    if body.is_empty() {
        return Err("write something first".into());
    }
    let (sender, status, admin) = with(|c| request_of(c, email, id))?.ok_or(format!("no request #{id}"))?;
    if admin {
        // The team answering, through the platform's own path, which also
        // rewrites the site's thread; an open request moves to working.
        super::platform::update(id, if status == "open" { "working" } else { "" }, &body, email)?;
        return Ok(Done::ok(""));
    }
    if sender != email {
        return Err("only its sender or an admin writes on a request".into());
    }
    with(|c| {
        let mut t = c.transaction()?;
        t.execute("insert into request_messages (complaint_id, author_email, kind, body) values ($1, $2, 'message', $3)", &[&id, &email, &body])?;
        t.execute("update complaints set thread_seen_at = now() where id = $1", &[&id])?;
        // A sender writing on a closed request has more to say: it opens again.
        let reopened = t.execute("update complaints set status = 'open', resolved_at = null, resolved_by = null where id = $1 and status in ('resolved', 'wontfix')", &[&id])?;
        if reopened == 1 {
            t.execute("insert into request_messages (complaint_id, author_email, kind, body) values ($1, $2, 'status', 'open')", &[&id, &email])?;
        }
        t.commit()?;
        Ok(Done::ok(""))
    })
}

pub fn request_status(email: &str, id: i64, status: &str) -> Result<Done, String> {
    if !REQUEST_STATUSES.contains(&status) {
        return Err(format!("{status}: not a request status"));
    }
    let (sender, now, admin) = with(|c| request_of(c, email, id))?.ok_or(format!("no request #{id}"))?;
    if now == status {
        return Ok(Done::ok(""));
    }
    if admin {
        super::platform::update(id, status, "", email)?;
        return Ok(Done::ok(format!("Request #{id}: {status}.")));
    }
    if sender != email || !matches!(status, "resolved" | "open") {
        return Err("a request's sender can mark it resolved, or open it again".into());
    }
    with(|c| {
        let mut t = c.transaction()?;
        t.execute(
            "update complaints set status = $2, resolved_at = case when $2 = 'resolved' then now() else null end, \
               resolved_by = case when $2 = 'resolved' then $3 else null end where id = $1",
            &[&id, &status, &email],
        )?;
        t.execute("insert into request_messages (complaint_id, author_email, kind, body) values ($1, $2, 'status', $3)", &[&id, &email, &status])?;
        t.commit()?;
        Ok(Done::ok(format!("Request #{id}: {status}.")))
    })
}

pub fn request_seen(email: &str, id: i64) -> Result<Done, String> {
    with(|c| {
        c.execute("update complaints set thread_seen_at = now() where id = $1 and lower(email) = $2", &[&id, &email])?;
        Ok(Done::ok(""))
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_keys() {
        assert_eq!(group_id("#12"), Some(12));
        assert_eq!(group_id(" #7 "), Some(7));
        assert_eq!(group_id("ada"), None);
        assert_eq!(group_id("#x"), None);
    }

    #[test]
    fn clips_bodies() {
        assert_eq!(clip("  hi  "), "hi");
        assert_eq!(clip(&"é".repeat(MAX_BODY + 10)).chars().count(), MAX_BODY);
    }

    /// Against the platform's database, reading only: an address with no
    /// account stamps no presence and opens no chat, so nothing is written.
    /// `MESSENGER_TEST_ADMIN=<an admin's email> cargo test -- --ignored`
    #[test]
    #[ignore]
    fn queries_run_on_the_real_tables() {
        let nobody = "nobody@example.invalid";
        let i = inbox(nobody, "").expect("inbox");
        assert_eq!(i.me, "");
        assert!(inbox(nobody, "#-1").expect("group thread").chat.is_empty());
        assert!(inbox(nobody, "no-such-user-xyz").expect("dm thread").chat.is_empty());
        find(nobody, "a").expect("find");
        assert!(referrals(nobody, true).expect("referrals").is_empty(), "a stranger sees no referrals");
        assert!(resolve(nobody, -1, "done", "").is_err(), "a stranger resolves nothing");
        assert!(requests(nobody, true).expect("requests").requests.is_empty(), "a stranger sees no requests");
        assert!(request_status(nobody, -1, "resolved").is_err());
        assert!(request_post(nobody, -1, "hi").is_err());
        // The platform's R, end to end, with nothing written and no text sent:
        // file_complaint refuses an empty ask before it inserts; update_complaint
        // with no status and no reply only re-reads a request that is not there.
        assert_eq!(super::super::platform::file(nobody, "cove.ndexr.io", "", "", false).unwrap_err(), "Tell us what you need first.");
        super::super::platform::update(-1, "", "", nobody).expect("platform R runs");
        if let Ok(admin) = std::env::var("MESSENGER_TEST_ADMIN") {
            let r = requests(&admin, true).expect("admin requests");
            let open = r.requests.iter().filter(|q| matches!(q.status.as_str(), "open" | "working")).count();
            let waiting = r.requests.iter().filter(|q| q.unread).count();
            let msgs: usize = r.requests.iter().map(|q| q.messages.len()).sum();
            eprintln!("admin sees {} requests, {open} open, {waiting} waiting, {msgs} thread messages; domains {:?}", r.requests.len(), r.domains.len());
            assert!(r.admin && r.requests.iter().any(|q| !q.email.is_empty()));
            // The badge's own SQL, without inbox()'s presence stamp.
            let badge = with(|c| c.query_one(&format!("select {}", BADGE.replace("TEAM_", TEAM)), &[&admin.as_str(), &true]).map(|r| r.get::<_, i64>(0)));
            eprintln!("badge: {badge:?}");
            badge.expect("badge");
            let all = referrals(&admin, true).expect("admin referrals");
            eprintln!("admin sees {} referrals, {} open", all.len(), all.iter().filter(|r| r.status == "open").count());
            assert!(all.iter().all(|r| r.mine));
        }
    }

    #[test]
    fn names_by_column() {
        assert!(name("d.from_email").contains("lower(d.from_email)"));
        assert!(!name("x").contains("EMAIL"));
    }
}

/// Test-only SQL for the live Fix in exec test (messenger.rs).
#[cfg(test)]
pub fn test_sql_one(sql: &str) -> i64 {
    with(|c| Ok(c.query_one(sql, &[])?.get::<_, i64>(0))).unwrap()
}

#[cfg(test)]
pub fn test_sql_rows(sql: &str) -> Vec<String> {
    with(|c| Ok(c.query(sql, &[])?.iter().filter_map(|r| r.try_get::<_, String>(0).ok()).collect())).unwrap()
}

/// A file sent and fetched again through the real database, in a throwaway
/// group whose only member is a made-up address, so no person sees it; every
/// row and file it makes is removed. `cargo test -- --ignored chat_file`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn chat_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("cove-dm-test-{}", std::process::id()));
        std::env::set_var("COVE_DM_FILES", &dir);
        let me = format!("cove-test-{}@example.invalid", std::process::id());
        let gid: i64 = super::with(|c| {
            let id: i64 = c.query_one("insert into people_groups (name, created_by) values ('cove test', $1) returning id", &[&me])?.get(0);
            c.execute("insert into people_group_members (group_id, email, status, invited_by) values ($1, $2, 'member', $2)", &[&id, &me])?;
            Ok(id)
        })
        .unwrap();
        let png = crate::api::b64_encode(b"\x89PNG not really");
        let sent = super::send_file(&me, &format!("#{gid}"), "holiday.png", &format!("data:image/png;base64,{png}"), "the beach");
        let rows: Vec<(i64, String, String)> = super::with(|c| Ok(c.query("select id, kind, body from direct_messages where to_group = $1 order by id", &[&gid])?.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect())).unwrap();
        let last = super::with(|c| Ok(c.query_one(&format!("select {} from direct_messages where to_group = $1 and kind = 'file'", super::STAMP), &[&gid])?.get::<_, String>(0))).unwrap();
        let got = rows.first().map(|r| super::file(&me, r.0));
        let outsider = rows.first().map(|r| super::file("nobody@example.invalid", r.0));
        // Clean up before asserting, so a failure leaves nothing behind.
        super::with(|c| {
            c.execute("delete from direct_messages where to_group = $1", &[&gid])?;
            c.execute("delete from people_group_members where group_id = $1", &[&gid])?;
            c.execute("delete from people_groups where id = $1", &[&gid])?;
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(sent.is_ok(), "{sent:?}");
        assert_eq!(rows.iter().map(|r| (r.1.as_str(), r.2.as_str())).collect::<Vec<_>>(), [("file", "holiday.png"), ("text", "the beach")]);
        assert_eq!(last, "Photo");
        let got = got.unwrap().unwrap();
        assert_eq!((got.name.as_str(), got.bytes().unwrap()), ("holiday.png", b"\x89PNG not really".to_vec()));
        assert!(outsider.unwrap().is_err());
    }
}
