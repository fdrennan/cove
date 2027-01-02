//! What the UI and the machine say to each other — the same types whether the
//! machine is in-process (the desktop app) or across HTTP (`cove serve`,
//! the UI running in a browser). backend.rs carries them; host.rs answers
//! them; server.rs puts them on /api.

use serde::{Deserialize, Serialize};

/// Messages, as messenger.ndexr.io built it: its questions and answers.
pub mod messenger;

/// A typed question. The IDE runs code only by handing it to a kernel
/// (kernel.rs) in one of `Lang`'s languages: R, Python, or the Prefix shell.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "q", rename_all = "snake_case")]
pub enum Query {
    Probe,
    /// Where things live and which interpreters the kernels start in — asked,
    /// never assumed (host.rs keeps them in ~/.config/ndexr/cove.json there).
    Settings,
    SaveSettings { settings: Settings },
    /// The stack's Lmod modules that bring an R or a Python: env/, R/, Python/
    /// (Inlet 0004, the module picker).
    Modules,
    /// Hand code to a kernel; it starts on first use. Returns at once — the
    /// output arrives through `Poll`.
    Eval {
        lang: Lang,
        code: String,
        /// The file it came from and the line it starts on (the editor):
        /// R keeps them as the code's source references, so the debugger
        /// says - and the editor highlights - where it stopped in that file.
        #[serde(default)]
        at: Option<(String, usize)>,
    },
    /// Everything the kernel said after transcript line `since`, and its state.
    Poll { lang: Lang, since: usize },
    /// What may finish the word before `cursor` (characters) in `line`,
    /// asked of the live session so it knows the session's objects and the
    /// environment's commands (operator, 2026-10-15: "each language needs its
    /// autocomplete running"). Only while the kernel is idle.
    Complete { lang: Lang, line: String, cursor: usize },
    /// The editor's completion (ide.rs `editor_complete`): `lang` is the
    /// code's language at the cursor - "r", "python", "julia" and "shell"
    /// complete in their session, from what it has loaded (argument names
    /// inside a call included); "rust" asks rust-analyzer about the crate the
    /// file is in (lsp.rs), which needs the whole `text` and the line's index
    /// `row`. `line` is the cursor's line, `col` the cursor in it (chars).
    CodeComplete {
        path: String,
        lang: String,
        line: String,
        col: usize,
        #[serde(default)]
        text: String,
        #[serde(default)]
        row: usize,
    },
    /// What the editor knows of an R name (boxcomplete.rs `resolve`):
    /// `alias$name`, a name a box::use attaches, a module alias or a
    /// function `text` defines - where it is defined, its signature, its
    /// roxygen title and @params. Answers `Option<Intel>`.
    RIntel { path: String, text: String, word: String },
    /// The toolchain a file is in (host/toolchain.rs): its language, the
    /// project folder, the modules its tools load from, and each role -
    /// format, diagnose, language server, test, build, debug, repl - as the
    /// tool that fills it or why none does. Answers `Toolchain`.
    Toolchain { path: String },
    /// `text` (the editor's unsaved buffer) formatted by the file's formatter.
    /// Answers `ToolRun` with `text` set; the buffer is never written here.
    FormatCode { path: String, text: String },
    /// The file on disk checked by its language's diagnose tool. Answers
    /// `ToolRun` with `diagnostics`, each a line, column and message.
    Diagnose { path: String },
    /// The project's tests, by its language's runner. Answers `ToolRun`.
    RunTests { path: String },
    /// An ask in the R, Python or shell input - Agent ticked, or spoken (operator, 2026-10-18):
    /// code in `lang` for what was asked, written with the console's recent
    /// lines and environment as `context`. The language model is OpenAI's, not
    /// Claude - this is the shell's quick helper, not the Agents tab. The
    /// answer goes into the input for the person to read and run.
    Assist { lang: Lang, ask: String, context: String },
    Interrupt { lang: Lang },
    /// Kill and start clean, in the interpreter the settings name now.
    /// `saved`: the environment a save just put in effect, when the restart
    /// follows one rather than a person's click. If the session has moved to
    /// another since (a second browser on it opened another project), that
    /// save does its own restarts and this one is skipped.
    Restart {
        lang: Lang,
        #[serde(default)]
        saved: Option<String>,
    },
    /// Kill and leave stopped: a console the environment does not bring.
    Stop { lang: Lang },
    /// One of a kernel's plots, as base64 PNG.
    Plot { lang: Lang, n: usize },
    /// A site's own icon, 64 px PNG (PlotData), from its .cove/site/ (site-identity.py).
    SiteIcon { host: String },
    /// The interpreter's installed packages (R: installed.packages; Python: pip).
    Packages { lang: Lang },
    /// One object of a kernel's global environment as a table (the data
    /// viewer, R's `View()`); it arrives in `KernelView::table`.
    View { lang: Lang, name: String },
    /// The ndexr stack's CVMFS client on this machine: start setting it up
    /// (`ndexr install cvmfs`), push the person's proxy / cache settings to it,
    /// or try a proxy against our servers. Setup and apply run as jobs; their
    /// progress is `StackJob`.
    StackSetup,
    /// Build the stack on this machine from source (`ndexr stack up` into
    /// `StackView::build_dir`), no root; a job like `StackSetup`. `report`:
    /// the person allowed its errors to go to ndexr.io (`--report-errors`),
    /// and the build reruns on the release that fixes them (`--follow-releases`).
    StackBuild {
        #[serde(default)]
        report: bool,
    },
    StackApply { cvmfs: CvmfsSettings },
    /// Bring a language set's packages to this machine (`ndexr pkgs sync
    /// <set>`, as root, into /opt/ndexr/site-library): CernVM-FS carries the
    /// modules, not the sets' packages, so a laptop's env/Julia/1.11.7 had
    /// none (operator, 2026-11-19: "why isnt our deployed julia seeing its
    /// packages?"). A job like `StackSetup`, followed by `StackJob`.
    StackPkgs { set: String },
    StackTest { proxy: String },
    StackJob,
    /// The stack installed on this machine (stack.rs `local_install`): the
    /// build's state and steps from its own files in <dir>/.build, its last
    /// log lines, and the modules it has. Read from disk - no network.
    LocalInstall,
    /// `quarto render` an .qmd / .Rmd / .ipynb in the picked modules, as a
    /// job; `RenderJob` reports it and names the HTML it wrote.
    Render { path: String },
    RenderJob,
    /// Bring a .docx, .tex, .html … in as a .qmd beside it (host/import.rs);
    /// answers `Imported`.
    Import { path: String },
    /// The ndexr domains the person can open: under the project folder (a
    /// cell starts there, in its domains/), one level of owner folders deep.
    ListDomains,
    /// The slim half of route.ndexr.io's provisioning: lay down
    /// `<parent>/<host>/` (module.r, CONTEXT.md, a git repo) for the person to
    /// work in. Publishing it - DNS, certificate, vhost - stays route's.
    /// `rust`: start it as a Rust app instead (templates/rust-app: a minimal
    /// Cove - egui UI, a small server, a media core over FFmpeg).
    /// `starter` names the template (starters.rs); empty is the older client's
    /// choice, read from `rust`.
    CreateDomain { host: String, parent: String, #[serde(default)] rust: bool, #[serde(default)] starter: String },
    /// Make an existing project another framework (host.rs convert_domain):
    /// its app moved, whole, into .cove/was/<framework>-<time>/, `starter`
    /// laid in its place on the same port. The agent then rebuilds the old
    /// app in the new one (ide.rs). Answers `Converted`.
    ConvertDomain { host: String, starter: String },
    /// Which starters this person may begin or convert a project with
    /// (`StarterPolicy`). Answered by the signed-in server (multiuser.rs), which
    /// knows who is asking; anywhere else there is no limit.
    StarterPolicy,
    /// An admin sets which starters everyone else may use; None lifts the
    /// limit. Kept by the signed-in server in /etc/cove/starters.json.
    /// `unrestricted`: the usernames the limit does not apply to; None (an
    /// older client) keeps the list as it is.
    SetStarterPolicy { allowed: Option<Vec<String>>, #[serde(default)] unrestricted: Option<Vec<String>> },
    /// Whether rtk compresses what the agents' commands print in project
    /// `host` (scripts/rtk/README.md: every agent's Bash calls go through it
    /// unless an admin turns it off for a project). `on` Some sets it - an
    /// admin on a Cove server people sign in to only (server/rtk.rs).
    /// Answers `RtkProject`.
    ProjectRtk { host: String, #[serde(default)] on: Option<bool> },
    /// Name `modules` as the environment of the folder `dir` (its
    /// `.ndexr-env`), or "" to stop naming one; returns what it names now.
    PinEnv { dir: String, modules: String },
    /// git.ndexr.io's per-owner sweep: `ndexr bulk-commit <root>`, which
    /// commits and pushes every repo under the person's domains folder, as a
    /// job; `PushJob` reports it.
    PushAll { root: String },
    PushJob,
    /// The build machines (boxes.rs), and one of them kicked off, its build
    /// stopped, shut down or terminated (`verb`: up, down, shutdown,
    /// terminate) - as n-box.ndexr.io does. Answered by `cove multiuser`
    /// for an ndexr admin only; every session and the desktop app refuse.
    Boxes,
    /// The machine Cove runs on: CPU, memory and disk (vitals.rs), as the
    /// ndexr bar shows admins. Answered by `cove multiuser` for an ndexr admin
    /// only.
    HostVitals,
    BoxAct { server: String, verb: String },
    BoxJob { server: String },
    /// git.ndexr.io's Archive (retire): prove the domain's whole history is in
    /// S3, then remove its working tree - as a job; `ArchiveJob` reports it.
    Archive { host: String },
    ArchiveJob,
    /// What stands in front of https://<host>/ for a visitor: "open", "login"
    /// (the ndexr sign-in, which a signed-in person passes), "password" (a
    /// site page-password, whose form will not render inside a frame), "down",
    /// or "http <code>".
    SiteGate { host: String },
    /// A picture of the project's running app (a PNG, base64), or why there
    /// is none: what App shows in a headset's 3D space (host/picture.rs).
    PagePicture { host: String },
    /// A project's own measured progress, when its app answers
    /// GET /status.json with a `progress` object (riemann.ndexr.io's
    /// riemann.status/1): from its port when it runs here (`port`), else its
    /// public address. None for every other project. Read only.
    SiteProgress { host: String, port: String },
    /// The person's own Claude (setup.rs, operator 2026-10-15: "a clear
    /// end-to-end setup on startup to get their claude credentials working
    /// with cove"): where they stand, connect a token or key, remove it. The
    /// same store and wording as console.ndexr.io's Claude tab
    /// (credentials.ndexr.io/connect.r). A desktop app asks api.ndexr.io
    /// instead (account.rs `claude`).
    ClaudeStatus,
    ClaudeConnect { token: String },
    ClaudeForget,
    /// The person's own OpenAI account, for the GPT models on a computer or
    /// server with no ndexr platform (host/localagent/codex.rs, operator
    /// 2026-11-27: "open AI is used and users need to be able to do that as
    /// well"): OpenAI's Codex CLI installed for them, their API key kept for
    /// them, or Codex's own ChatGPT sign-in. Answered by the person's session.
    OpenAiStatus,
    /// The models on the model server the deployment names (Settings
    /// .models_url, else COVE_MODELS_URL; host/localagent/models.rs): offered
    /// in the agent's picker as `local:<id>` and run on OpenCode.
    LocalModels,
    /// The models Anthropic and OpenAI offer now, for the agent's picker
    /// (host/offered.rs): the platform reads them with its own keys.
    OfferedModels,
    /// The models the person's own Amazon Bedrock offers.
    BedrockModels,
    OpenAiConnect { key: String },
    OpenAiForget,
    CodexInstall,
    /// Credentials kept in the person's own AWS Secrets Manager, reached with
    /// short-lived keys from their sign-in - Okta through IAM Identity
    /// Center, Okta directly, or a profile on this computer (host/secrets.rs,
    /// operator 2026-11-29: "credential management must be done through
    /// either ndexr secret manager through aws or user's aws secret manager",
    /// "integrate okta login and okta aws credential short leved auth
    /// tokens"). Every one answers an AwsView, which never holds a value.
    AwsStatus,
    AwsSave { setup: AwsSetup },
    AwsSignIn,
    AwsSignOut,
    /// Keep a key ("claude" or "openai") in Secrets Manager, once checked.
    SecretPut { kind: String, value: String },
    SecretRemove { kind: String },
    /// Move the key kept in a file on this computer into Secrets Manager,
    /// and delete the file once it reads back the same.
    SecretMove { kind: String },
    /// The Account tab (2026-10-15, operator: port credentials.ndexr.io,
    /// api.ndexr.io's keys and box/my/recent into Cove for all users): the
    /// person's account, cell, domains, API keys, key events and Claude, from
    /// api.ndexr.io/account.r - through the platform R here, through
    /// api.ndexr.io by the app's key on a desktop (account.rs `overview`).
    Account,
    /// Revoke one of the person's API keys; answers the account again.
    RevokeKey { key_id: String },
    /// The domain's agent - exec.ndexr.io's workflow: one turn through the
    /// platform's own host_run_claude, in the domain's thread (_domain/<host>),
    /// resuming its last session. Returns at once; `AgentPoll` streams it.
    /// `cwd`: a folder inside the domain to run at instead of the domain's
    /// own (the Files tab's file asks run at the file's folder); such a run
    /// starts a fresh session, since a session belongs to the folder it ran in.
    AgentRun {
        domain: String,
        prompt: String,
        model: String,
        #[serde(default)]
        cwd: Option<String>,
        /// How the turn may act - "build" (Auto: it does the work), "plan"
        /// (thinks it through, changes nothing) or "ask" (answers, read-only);
        /// exec.ndexr.io's modes. Absent is "build".
        #[serde(default)]
        mode: Option<String>,
        /// Start a new session rather than carry on the thread's last one: a
        /// saved thread brought back "as it was" (project/agent_keep.rs).
        #[serde(default)]
        fresh: bool,
    },
    /// A run's stream from byte `offset`: what it said and did since.
    AgentPoll { id: String, offset: u64 },
    AgentStop { id: String },
    /// The domain thread's recent turns, as the in-app chat shows them.
    AgentHistory { domain: String },
    /// An agent's threads (host/threads.rs): `op` "list" its threads, "new"
    /// puts the current one away and starts another, "open" reads the past
    /// thread `id` (the last run id it holds).
    AgentThreads {
        domain: String,
        op: String,
        #[serde(default)]
        id: String,
    },
    /// Messages waiting for the run going in the domain's thread
    /// (host/queue.rs). The server keeps them and starts them, so a closed
    /// window loses none: `op` "list", "add" (`ask`), "drop", "up", "down" or
    /// "now" (beside the run going) on message `id`. "pick" keeps `ask`'s
    /// model and mode as the thread's choice. Answers a `QueueView`.
    AgentQueue {
        domain: String,
        op: String,
        #[serde(default)]
        id: String,
        #[serde(default)]
        ask: Option<QueueAsk>,
    },
    /// The Terminal tab (term.rs): a real terminal - bash on a pty, as the
    /// person, so vim, ranger, top and claude run in it. `id` 0 attaches to
    /// the session's terminal, starting one if there is none. Answers what it
    /// printed after byte `offset`, waiting up to a quarter second for some;
    /// `rows` × `cols` resizes it.
    Term { id: u32, offset: u64, rows: u16, cols: u16 },
    /// Keys typed into terminal `id`, as the bytes an xterm sends.
    TermWrite { id: u32, input: String },
    /// End terminal `id` and what runs in it; the next `Term` with id 0 starts afresh.
    TermKill { id: u32 },
    /// Help › Send a request: one request on complaints.ndexr.io, as the
    /// site's REQUEST dialog files it, with what was pasted, dropped or
    /// picked into it. Answers its id.
    SendRequest {
        domain: String,
        what: String,
        trying: String,
        blocked: bool,
        #[serde(default)]
        files: Vec<Attachment>,
    },
    /// A name of their own (ndexr.org): whether ndexr's registrar (Amazon
    /// Route 53) sells it, and for how much, before anyone asks for it
    /// (host/registrar.rs).
    DomainQuote { name: String },
    /// An admin's yes to request `request` (a "register a domain" one, filed
    /// from Projects): the name is bought for its sender and set up as their
    /// site (provision_start: zone, DNS, HTTPS, routing). Answers the host.
    DomainRegister { request: i64 },
    /// Messages (inbox.rs): the person's requests and their threads (an
    /// admin's: everyone's, with `all`), who is live and public, and the chat
    /// with `chat` (a username, "" = none). Also stamps them as here.
    /// The project search's view of ndexr (ide.rs project_finder, the New
    /// project dialog): the shares offered to me that I have not taken, and
    /// which of `names` someone else already holds - so a name that is taken
    /// is never offered to create (operator, 2026-11-03).
    ProjectNames {
        #[serde(default)]
        names: Vec<String>,
    },
    /// Messages, as messenger.ndexr.io built it (api/messenger.rs): every
    /// question its screens ask, answered by Cove's server (host/messenger).
    Messenger { ask: messenger::Query },
    Inbox {
        #[serde(default)]
        all: bool,
        /// A username, or "#<id>" for a group's chat.
        #[serde(default)]
        chat: String,
        /// Chat's search: public people whose name holds it (InboxView.found).
        #[serde(default)]
        find: String,
    },
    /// Something done in Messages: a message on a request, its status, the
    /// public switch, a direct message, a thread read.
    InboxAct { act: InboxAct },
    /// A file sent in Chat, for its sender or the person it went to.
    DmFile { id: i64 },
    /// How the applications reach people (host.rs `serving`, the atlas's
    /// serving column): each apex's DNS and address, the router and its
    /// tunnel, this machine, nginx, and whether each upstream the domains'
    /// targets name answers. An ndexr admin only.
    Serving { apexes: Vec<String>, targets: Vec<String> },
    /// Packages (pkgflow.rs): every language set through the whole cycle -
    /// the kit's manifest, the build machines, S3, this host's library, the
    /// CVMFS module, the sessions loading it - and, for `set` ("" = none),
    /// each of its packages at each stage. Answered by the root server, which
    /// reads the kit and the sessions; the session counts are an admin's only.
    /// No view asks it since the Packages mode went (2026-10-29); it stays
    /// answered for releases that still have that mode open.
    PackageFlow {
        set: String,
        /// A package of `set` to trace: its dependencies, what needs it, the
        /// toolchain under it, and where it is at each stage.
        #[serde(default)]
        package: String,
    },
    /// Go's Recap (recap.rs): the last `minutes` of work everywhere, as
    /// sections and as words to read aloud. An ndexr admin only.
    Recap { minutes: u32 },
    /// Go's Briefing (brief.rs): the recap as a spoken episode, written and
    /// voiced on the server. Answers with where it has got to; ask again
    /// until `state` is ready. `fresh` makes a new one. An ndexr admin only.
    RecapBrief { minutes: u32, #[serde(default)] fresh: bool },
    /// Speak (brief.rs `spoken`): an agent's finished reply, said aloud only
    /// when the person asked something or the agent needs them. Answers with
    /// the line and its mp3, or an empty line for nothing worth saying.
    Spoken { asked: String, reply: String },
    /// How many agent runs are going in each of these projects' threads (the
    /// tabs' activity: ide.rs tab_strip). Only the ones the person may see.
    AgentBusy { domains: Vec<String> },
    /// Listen under a reply (brief.rs `read_aloud`): the whole reply, read
    /// aloud as it is - no choosing, unlike Speak. Answers with the text read
    /// and its mp3.
    ReadAloud { text: String },
    /// A folder's entries. `all`: dotfiles and what .gitignore names too
    /// (Files' Show hidden files); left out by default for a clean listing.
    ListDir { path: String, #[serde(default)] all: bool },
    /// The Tree tab (host/tree.rs): every folder and file under `path` in
    /// one answer, Files' rules for what is hidden unless `all`.
    Tree { path: String, #[serde(default)] all: bool },
    ReadFile { path: String },
    /// The end of a project's app log (host.rs `app_log`): what its run.sh
    /// writes, as up.sh redirects it - the Logs tab follows it.
    /// `build` true: the last Build's output (.cove/run/build.log) instead.
    AppLog { path: String, #[serde(default)] build: bool },
    /// This machine's Slurm cluster and the jobs the project at `path`
    /// submitted (host/slurm.rs). `here` false: no cluster to submit to.
    Slurm { path: String },
    /// Submit a job from the project at `path`: sbatch, as the person, with
    /// the project's stack loaded. Answers `Submitted`.
    SlurmSubmit { path: String, spec: JobSpec },
    SlurmCancel { path: String, id: String },
    /// The end of a job's output (.cove/run/jobs/<id>.log).
    SlurmLog { path: String, id: String },
    /// What the project at `path` runs on a schedule, and how it went
    /// (host/schedule.rs). Answers `Schedules`.
    Schedules { path: String },
    /// "save" `spec`, or "drop", "run", "stop" the one named `id`; "here"
    /// lets this machine run them. Answers `Schedules` as they are after.
    ScheduleAct { path: String, op: String, id: String, #[serde(default)] spec: Option<Schedule> },
    ScheduleLog { path: String, id: String, at: i64 },
    /// Where failed runs are said: a chat's incoming webhook, "" for nowhere.
    /// Answers its host.
    ScheduleAlerts { value: String },
    /// The requests the web server has answered for one of the person's own
    /// sites (host.rs `site_requests`): what every app - Shiny, React, Rust,
    /// Python, Julia - is doing, read from the one place all of them pass
    /// through, so no app's code has to log anything. Answered as root by
    /// `cove multiuser` for the person's own domains only.
    SiteRequests { host: String },
    /// Find in files (host.rs `grep`): every line under `root` that matches.
    Grep { root: String, query: String, case: bool, regex: bool },
    /// `ndexr glimpse` of a folder (host.rs `glimpse`): its tree and each
    /// file's text as one block, for the Files pane's Copy glimpse (request #164).
    Glimpse { path: String },
    /// Make the project another type (dotcove.rs TYPES, set_type): Settings ›
    /// Info's Type menu. Answers what it is now.
    AppType { host: String, language: String },
    /// Put the person's Rust app live (app/assets/deploy-app.sh, run by `cove
    /// multiuser`): built and served as them, routed at https://<host>/.
    DeployApp { host: String },
    /// That deploy's progress: its lines, running, and how it ended.
    DeployJob { host: String },
    /// Build, Up or Down a project (apps.rs): its own build.sh / up.sh /
    /// down.sh, run in the person's session as them - the app contract
    /// (testy.ndexr.io/APP-CONTRACT.md). verb: "build" | "up" | "down".
    AppAction { host: String, verb: String },
    /// What the project is (its app.env, or inferred) and whether it answers.
    AppStatus { host: String },
    /// That project's Build / Up / Down job as far as it got.
    AppJob { host: String },
    /// Every background job this session has run (Build, Start, Publish,
    /// Render, Push, Install…), running first, then newest (the Background
    /// jobs window). Only `open`'s carries its whole log; the rest their
    /// last line.
    Jobs { open: String },
    /// Stop that job and all it started.
    JobStop { kind: String },
    /// Publishing to Posit Connect Cloud, Posit's hosting outside ndexr
    /// (host/posit.rs): what the project is to Posit, the files a publish
    /// sends, the account kept, and where it was published before.
    PositStatus { host: String },
    /// Keep the person's Connect Cloud account and client credentials
    /// (login.posit.cloud/identity/credentials), 0600 in their home.
    PositAccount { account: String, client_id: String, client_secret: String },
    /// Forget them.
    PositForget,
    /// Publish the project to Connect Cloud: these files, under this title,
    /// with Posit's own rsconnect (R) or rsconnect-python, as a job.
    PositPublish { host: String, title: String, files: Vec<String> },
    /// That publish as far as it got.
    PositJob { host: String },
    /// What `cove multiuser`'s supervisor (server/supervisor.rs) holds for the
    /// project: wanted up or down, its state and its last failed start. None
    /// when it is not supervised; an error anywhere else.
    AppSupervision { host: String },
    /// A project's saved versions, newest first (Versions): what the autosave
    /// service and Save committed, mirrored to the private S3 git archive.
    Versions { host: String },
    /// Put a saved version back: what is there now is saved as a version
    /// first, then the project's files become that version's, as a new one.
    VersionRestore { host: String, sha: String },
    /// The project's versions running side by side, each at its own name
    /// `<label>--<ver>.<domain>`, and which one `<label>.<domain>` serves
    /// (cove multiuser, server/versions.rs). Answers AppVersions.
    AppVersions { host: String },
    /// verb "run" | "promote" | "stop" | "pin" | "unpin" on version `ver` (a
    /// commit's sha; "dev", the working copy, for promote). run and promote
    /// go on in the background; the AppVersions that comes back says so.
    AppVersionAct { host: String, ver: String, verb: String },
    /// The project's container image, made, published to ECR and kept by
    /// ndexr (`ndexr image`, docs/container-images.md): `verb` "status" what
    /// is published and what it needs to run (ImageStatus); "build" a new
    /// version, as a job (JobView); "job" that build as far as it got;
    /// "pull" a short-lived login that pulls only this owner's images
    /// (ImageLogin).
    Image { host: String, verb: String },
    /// The project's record (record.rs): `capture` reads it off the running
    /// app and saves `.cove/record.json`; otherwise the saved one (RecordView).
    Record { host: String, capture: bool },
    /// The Git window (gitview.rs): the files one version changed against its
    /// first parent - each with how (A, M, D, R, or ? for not yet tracked) and
    /// lines added and removed. `sha` "" is what changed since the last saved
    /// version, untracked files included.
    GitChanges { host: String, sha: String },
    /// One file's unified diff in that version (`old` is its name before a
    /// rename, else ""); `sha` "" against the last saved version.
    GitDiff {
        host: String,
        sha: String,
        path: String,
        #[serde(default)]
        old: String,
        /// For `sha` "": "staged" (the last version against the index),
        /// "unstaged" (the index against the files), or "" both at once.
        #[serde(default)]
        area: String,
        /// The whole file as context, for a viewer that folds it itself.
        #[serde(default)]
        full: bool,
    },
    /// The changes not saved yet in their parts (host/git.rs status_at):
    /// each file with `area` "staged", "unstaged" or "untracked".
    GitStatus { host: String },
    /// The project's branches and the version each is at (host/git.rs
    /// branches_at), for the Git window's history.
    GitBranches { host: String },
    /// One file as it was at a saved version (`git show <sha>:<path>`): a
    /// thread kept with a save, .cove/agent/thread.md (agent_keep.rs).
    GitFileAt { host: String, sha: String, path: String },
    /// A patch put to work (host/git.rs patch_at): `action` "stage",
    /// "unstage", "revert", "apply" or "check".
    GitPatch { host: String, action: String, patch: String },
    /// A shell command in `dir`, as the person, in a login shell (the ndexr
    /// stack on PATH): its exit code and output (host.rs run_command). The
    /// MCP connector's run_command; the Terminal stays the person's own way.
    RunCommand { dir: String, command: String, timeout_secs: u64 },
    /// The person's Claude connectors (server/mcp.rs): what each may do,
    /// and Revoke. Answered by `cove multiuser`.
    McpGrants,
    McpRevoke { id: String },
    /// Route a published domain to its app's APP_PORT (app/assets/route-app.sh,
    /// run as root by `cove multiuser`): the one step of Up a person's session
    /// cannot take itself.
    AppRoute { host: String },
    /// Who may open one of my domains (Project › Access): its level, and,
    /// with `level` given, set it - "public" (everyone), "login" (anyone
    /// signed in), "owner" (me and the people and groups I share it with),
    /// "admin" for an admin only (app/assets/set-access.sh, run by `cove
    /// multiuser`). An empty `level` only reads.
    AppAccess {
        host: String,
        #[serde(default)]
        level: String,
    },
    /// Whether one of my projects is listed on the public viewer (ndexr.io's
    /// front page, /view/): APP_VIEWER in its .cove/app.env, read, and set
    /// with `on`. Off until its owner says so (host.rs app_viewer).
    AppViewer {
        host: String,
        #[serde(default)]
        on: Option<bool>,
    },
    /// One of my projects' page password (route.ndexr.io's lock, in Cove's
    /// Connections): set it with `password`, remove it with an empty one.
    /// Answered by `cove multiuser` for the owner, someone it is shared with
    /// to manage, or an admin; the password is never logged.
    SitePassword {
        host: String,
        #[serde(default)]
        password: String,
    },
    /// Delete's last step, after Archive removed the folder: give up the
    /// name - registry row, ownership and vhost (assets/release-project.sh,
    /// run by `cove multiuser`).
    ProjectRelease { host: String },
    /// Rename a published project (assets/rename-project.sh, run by `cove
    /// multiuser` as a job): its folder, its name in the registry and on the
    /// web, and the old address left as a 301 to the new one. `ProjectRenameJob`
    /// follows it.
    ProjectRename { from: String, to: String },
    ProjectRenameJob,
    /// An EasyBuild module's easyconfig (host.rs `easyconfig`): the one it
    /// was built from when it is installed, else the suite's recipe for it.
    Easyconfig { name: String, version: String },
    /// Each path's fingerprint - modified time and size, "" when it is not
    /// there - asked every second for the open files and the Files folder, so
    /// what changes on disk shows without a refresh (operator, 2026-10-14).
    Stamps { paths: Vec<String> },
    /// One fingerprint of a domain's site sources (host.rs `site_stamp`):
    /// asked every few seconds while a domain is open, so a change made by
    /// the agent, the Terminal or anything else reloads App - not only a save
    /// in Cove's own editor (operator, 2026-10-16).
    SiteStamp { path: String },
    /// A star's exact source as a domain project of the person's own
    /// (names.rs, source.rs): `upstream/<version>` the pristine source,
    /// `work/<version>` checked out. `kind` is the catalog's (prefix,
    /// easybuild, R, Python); `sets` the sets that list it; `env` the
    /// environment it is opened from, "" for the session's own.
    SourceOpen {
        kind: String,
        name: String,
        version: String,
        #[serde(default)]
        sets: Vec<String>,
        #[serde(default)]
        env: String,
    },
    /// Register `hosts` (a paradigm parent, then its project) as the signed-in
    /// person's, each only when a domain above it is already theirs - the
    /// same rule the agent applies to a new subdomain (host.rs CLAIM_R).
    DomainClaim { hosts: Vec<String> },
    /// Put a domain of the person's on the web - registry row, DNS, certificate,
    /// nginx vhost - with the platform's own provisioner (site_provision.r
    /// provision_start), as route.ndexr.io does (operator, 2026-10-18: "new
    /// sites start w/ a 404, they need to start with something running").
    /// Its module.r is never overwritten. Starts the slow half in the
    /// background; the site answers within a minute or two.
    PublishDomain { host: String },
    /// A project of theirs that is not on this machine: clone its saved
    /// repository into their domains folder, every branch, and answer it as a
    /// domain to open.
    DomainRestore { host: String },
    /// The workspace a Files path is in: what changed against upstream, its
    /// checkpoints and candidates (source.rs `status`).
    SourceStatus { path: String },
    /// Commit the workspace's changes on `work`.
    SourceCheckpoint { path: String, message: String },
    /// Build the workspace's checkpoint, in the session's environment, as a
    /// candidate of its own (job "candidate").
    CandidateBuild { path: String },
    /// A snippet against the published package, then against the candidate.
    CandidateTest { dir: String, code: String },
    /// The candidate job: building or testing, its output so far.
    CandidateJob,
    /// A new environment revision from an accepted candidate (source.rs
    /// `revise`): a module of the person's own, written once.
    EnvRevise { dir: String },
    WriteFile { path: String, text: String },
    /// The Files pane's explorer (host/fileops.rs), as the person: `op` is
    /// "file" (a new empty file), "folder", "rename" and "copy" (`path` to
    /// the absolute `to`; nothing is overwritten) or "trash" (moved to the
    /// person's trash, never deleted outright). Answers the path it made.
    FileOp { op: String, path: String, #[serde(default)] to: String },
    /// The Data tab (db.rs): a SQLite database's tables, views, columns and
    /// row counts. `path` "" is the person's own database (db.rs `own_db`),
    /// made on first open. Every Db* query reads only: the connection is
    /// opened read-only.
    DbSchema { path: String },
    /// One page of a table or view: `filter` matches any column as text,
    /// `sort` names a column. `count` asks for the matching total too (once
    /// per table / filter - it costs a scan).
    DbRows {
        path: String,
        table: String,
        offset: u64,
        limit: u64,
        #[serde(default)]
        filter: String,
        #[serde(default)]
        sort: Option<String>,
        #[serde(default)]
        desc: bool,
        #[serde(default)]
        count: bool,
    },
    /// One row in full (the grid cuts long values): by rowid.
    DbRow { path: String, table: String, rowid: i64 },
    /// A read-only statement of the person's own (SELECT, WITH, PRAGMA …).
    DbSql { path: String, sql: String },
    /// The person's storage against their plan (storage.rs): None where no
    /// `cove multiuser` measures it (a desktop, a cell). `refresh` asks for a
    /// new measure - after removing something - within ~10 s.
    Storage {
        #[serde(default)]
        refresh: bool,
    },
    /// Over the cap, "Let the agent clear it": removes only what rebuilds
    /// itself (storage.rs `clear`) and asks for a new measure.
    StorageClear,
    /// The env manifests (manifest.rs): every one with its counts and what is
    /// built here, and one with its records - from the ndexr CLI's kit, or
    /// repo.ndexr.io/env for a named set the kit lacks.
    Manifests,
    Manifest { name: String },
    /// Software › Install, the desktop app's: whether this machine can build
    /// the stack, start building the picked environments with the ndexr CLI
    /// (a job, kind "install"), its progress, Stop; and the person's builds
    /// as their account has them (api.ndexr.io/v1/builds, their key).
    InstallInfo,
    Install { install: crate::catalog::manifest::InstallRequest },
    InstallJob,
    InstallStop,
    MyBuilds,
    /// The person's record of what they did in Cove (host/ledger.rs): the
    /// last `days`, newest first, for one `domain` or ("") all of them.
    Ledger {
        #[serde(default)]
        days: u32,
        #[serde(default)]
        domain: String,
    },
    /// Record `of` in this session's record without running it: `cove
    /// multiuser` answers some of a person's queries itself (an agent turn on
    /// the platform) and tells their session, which writes as the person.
    LedgerNote { of: Box<Query> },
}

/// One action in the person's record (host/ledger.rs): when (unix seconds),
/// the query's name, the domain it touched and a short masked description.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub at: u64,
    pub act: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub what: String,
}

/// A domain in the record: how many actions and agent turns, first and last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LedgerDomain {
    pub domain: String,
    pub actions: u32,
    pub threads: u32,
    pub first: u64,
    pub last: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LedgerView {
    pub entries: Vec<LedgerEntry>,
    pub domains: Vec<LedgerDomain>,
    /// Every action in the window, all domains, before the list was cut.
    pub total: usize,
    pub days: u32,
}

/// Days since 1970-01-01 -> (year, month, day), proleptic Gregorian.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

impl Query {
    /// What only the platform answers, asked of it from a cell (desktop
    /// backend.rs, and a cell's own server.rs for any older client): an agent
    /// run lives on the platform (host.rs agent_run_as, as the person), so its
    /// polls, Stop, thread and the Claude sign-in it uses are asked there too -
    /// a cell answered a platform run's poll with an empty chunk, not an error.
    /// Messages and requests are the platform's database. Requests #183, #187.
    pub fn platform_only(&self) -> bool {
        matches!(
            self,
            Query::AgentRun { .. }
                | Query::AgentPoll { .. }
                | Query::AgentStop { .. }
                | Query::AgentHistory { .. }
                | Query::AgentThreads { .. }
                | Query::AgentQueue { .. }
                | Query::AgentBusy { .. }
                | Query::OfferedModels
                | Query::ClaudeStatus
                | Query::ClaudeConnect { .. }
                | Query::ClaudeForget
                | Query::SendRequest { .. }
                | Query::DomainQuote { .. }
                | Query::DomainRegister { .. }
                | Query::Inbox { .. }
                | Query::Messenger { .. }
                | Query::InboxAct { .. }
                | Query::ProjectNames { .. }
                | Query::Spoken { .. }
                | Query::ReadAloud { .. }
        )
    }
}

/// What registering a name would cost, read from the registrar
/// (host/registrar.rs). `state`: "available", "ours" (in ndexr's own
/// registrar account: set up, never bought), "taken", "unsold" (the
/// registrar does not sell its ending) or "unknown" (it did not say).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DomainQuote {
    pub name: String,
    pub state: String,
    /// US dollars for the first year, and each year after.
    pub price: f64,
    pub renew: f64,
    pub registrar: String,
}

/// A name bought on its own: one word and its ending (ndexr.org,
/// a-lab.science), never ndexr's own - names under another are made, not
/// bought (host/registrar.rs, the Projects search).
pub fn registrable(name: &str) -> bool {
    let n = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = n.split('.').collect();
    let label_ok = |l: &str| !l.is_empty() && l.len() <= 63 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !l.starts_with('-') && !l.ends_with('-');
    labels.len() == 2 && label_ok(labels[0]) && labels[1].len() >= 2 && labels[1].chars().all(|c| c.is_ascii_lowercase()) && n != "ndexr.io"
}

/// What a request filed from Projects to buy a name says it is (its
/// `trying`), so an admin's Messages offers Approve on it.
pub const REGISTER_TRYING: &str = "register a domain";

/// What a person's files take on ndexr's machine against their plan, as
/// `cove multiuser` measured them (storage.rs).
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct StorageView {
    /// billing's tier: "free", "paid" or "admin".
    pub plan: String,
    /// Bytes the plan allows; 0 = no cap (paid, admin).
    pub cap: u64,
    pub used: u64,
    /// Unix seconds of the measure; 0 = not measured yet.
    pub measured: u64,
    /// The biggest folders and files, two levels down, biggest first.
    pub top: Vec<StorageItem>,
    /// Unix seconds the keeper first saw them over the cap; 0 = under.
    #[serde(default)]
    pub over_since: u64,
    /// Seconds of grace left to get back under before growth stops, as of
    /// the read (storage.rs `of`); 0 once it has run out.
    #[serde(default)]
    pub grace_left: u64,
    /// `used`, split: the home's bytes and the owner folder's on the
    /// platform checkout (#821: ops.ndexr.io shows them apart).
    #[serde(default)]
    pub home_bytes: u64,
    #[serde(default)]
    pub owner_bytes: u64,
}

/// What `StorageClear` removed.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct StorageCleared {
    pub freed: u64,
    pub removed: Vec<String>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct StorageItem {
    pub path: String,
    pub bytes: u64,
}

/// How long someone over the cap has to clear it before uploads, new domains
/// and ordinary agent turns stop (operator, 2026-10-18: "give user 5 minutes
/// to clear").
pub const STORAGE_GRACE_SECS: u64 = 300;

impl StorageView {
    /// Past the cap at all - in grace or not.
    pub fn exceeded(&self) -> bool {
        self.cap > 0 && self.used > self.cap
    }

    /// Past the cap and out of grace: growth is held back.
    pub fn over(&self) -> bool {
        self.exceeded() && self.grace_left == 0
    }
}

/// Where a person subscribes: billing's screens, mounted in console.
pub const SUBSCRIBE_URL: &str = "https://console.ndexr.io/#billing";

/// 5000000000 → "5.0 GB" (decimal, as billing states the allowance).
pub fn gb(bytes: u64) -> String {
    if bytes < 100_000_000 {
        format!("{} MB", bytes / 1_000_000)
    } else {
        format!("{:.1} GB", bytes as f64 / 1e9)
    }
}

/// A database as the Data tab lists it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct DbSchema {
    pub path: String,
    pub bytes: u64,
    pub tables: Vec<DbTable>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct DbTable {
    pub name: String,
    /// "table" or "view".
    pub kind: String,
    /// None when it could not be counted (a view that fails, a locked file).
    pub rows: Option<i64>,
    pub cols: Vec<DbCol>,
    /// Rows have a rowid (a plain table), so one row can be asked for in full.
    pub rowid: bool,
    /// Its indexes: (name, CREATE INDEX …).
    pub indexes: Vec<(String, String)>,
    /// Its own CREATE statement.
    pub sql: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct DbCol {
    pub name: String,
    /// The declared type, as written ("" when none).
    pub ty: String,
    pub pk: bool,
    pub notnull: bool,
    pub default: Option<String>,
}

/// Rows, as text: None is NULL. Values longer than `DbPage::CUT` characters
/// come cut, ending in "…"; a blob comes as "‹blob N bytes›".
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct DbPage {
    pub cols: Vec<String>,
    pub types: Vec<String>,
    /// Each column holds only numbers on this page (they align right).
    pub nums: Vec<bool>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Each row's rowid, when the table has them.
    pub rowids: Vec<i64>,
    /// Matching rows in all, when asked for (`count`).
    pub total: Option<i64>,
    /// More rows were there than came (a statement's results stop at `SQL_MAX`).
    pub more: bool,
    /// How long the database took, in milliseconds.
    pub ms: f64,
}

impl DbPage {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // native only (db.rs)
    pub const CUT: usize = 2000;
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub const SQL_MAX: usize = 5000;
}

/// A database file the Data tab opens rather than the editor, by extension.
pub fn is_sqlite(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_ascii_lowercase().as_str(), "sqlite" | "sqlite3" | "db" | "db3" | "s3db" | "sl3"))
}

/// The consoles: R and Python, the languages the IDE is for from the start,
/// and the Prefix shell - bash inside the stack's Gentoo Prefix with `ml`, the
/// pimp's Terminal for everything that is neither (2026-10-13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    R,
    Python,
    Shell,
    /// Julia, a session of its own (operator, 2026-10-20: "cove needs julia
    /// support like we have for R and Py and Shell"): `ml Julia` from the
    /// stack, else julia on PATH.
    Julia,
}

impl Lang {
    /// The sessions that exist: R (with Python inside it, through reticulate)
    /// and the Prefix shell. Each has a console.
    pub const CONSOLES: [Lang; 3] = [Lang::R, Lang::Shell, Lang::Julia];

    /// The session code in this language runs in. Python is not a process of
    /// its own (operator, 2026-10-13: "a multilingual single syntax ide
    /// through reticulate"): it runs inside R.
    pub fn session(self) -> Lang {
        match self {
            Lang::Python => Lang::R,
            l => l,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Lang::R => "R",
            Lang::Python => "Python",
            Lang::Shell => "Shell",
            Lang::Julia => "Julia",
        }
    }

    /// The console prompt, as each interpreter draws its own.
    pub fn prompt(self) -> &'static str {
        match self {
            Lang::R => ">",
            Lang::Python => ">>>",
            Lang::Shell => "$",
            Lang::Julia => "julia>",
        }
    }

    /// The prompt for a statement's second line on.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // native only (kernel.rs / stack.rs)
    pub fn continuation(self) -> &'static str {
        match self {
            Lang::R => "+",
            Lang::Python => "...",
            Lang::Shell => ">",
            Lang::Julia => "      ",
        }
    }

    /// From a file name: .R/.r → R, .py → Python, .sh → the shell; a
    /// document (.qmd/.Rmd) is R outside its chunks.
    pub fn of_path(p: &str) -> Option<Lang> {
        let ext = p.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
        match ext.as_str() {
            "r" | "rmd" | "qmd" | "rprofile" => Some(Lang::R),
            "py" | "pyw" => Some(Lang::Python),
            "sh" | "bash" => Some(Lang::Shell),
            "jl" => Some(Lang::Julia),
            _ => None,
        }
    }

    /// A chunk header's engine: ```{r}, ```{python}, ```{bash}.
    pub fn of_engine(e: &str) -> Option<Lang> {
        match e.to_ascii_lowercase().as_str() {
            "r" => Some(Lang::R),
            "python" | "py" => Some(Lang::Python),
            "bash" | "sh" | "shell" => Some(Lang::Shell),
            "julia" | "jl" => Some(Lang::Julia),
            _ => None,
        }
    }
}

/// A Quarto or R Markdown document: chunks of R, Python and bash in prose,
/// each chunk run in its own language's console.
pub fn is_document(p: &str) -> bool {
    p.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_ascii_lowercase().as_str(), "qmd" | "rmd"))
}

/// A file the toolchain registry (host/toolchain/registry.json) names a
/// language for, by extension: the editor shows Format and Check on it. Read
/// from the registry itself, which the web build has no host module to ask.
pub fn code_language(p: &str) -> bool {
    static EXTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let exts = EXTS.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/host/toolchain/registry.json"))).unwrap_or_default();
        v["languages"].as_array().into_iter().flatten().flat_map(|l| l["extensions"].as_array().cloned().unwrap_or_default()).filter_map(|e| e.as_str().map(str::to_owned)).collect()
    });
    p.rsplit('/').next().unwrap_or(p).rsplit_once('.').is_some_and(|(_, e)| exts.iter().any(|x| x == e))
}

/// What Render (Ctrl+Shift+K) turns into a page for the Viewer: a Quarto or R
/// Markdown document, a notebook, Markdown, a page already written, or the
/// file that names a whole site - a Quarto project, a Jupyter Book, MkDocs.
pub fn renders(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
    is_document(p)
        || matches!(name.as_str(), "_quarto.yml" | "_quarto.yaml" | "_toc.yml" | "mkdocs.yml" | "mkdocs.yaml")
        || name.rsplit_once('.').is_some_and(|(_, e)| matches!(e, "ipynb" | "md" | "markdown" | "html" | "htm"))
}

/// The first local web address in `text` - what a server prints when it
/// starts (`quarto preview`, `shiny::runApp`, `jupyter-book`, `mkdocs serve`,
/// `python -m http.server` …), found the way Positron's app launcher and
/// RStudio's Quarto job find it. Given back as `http://127.0.0.1:<port>/<path>`.
pub fn local_url(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let tail = &rest[i..];
        let after = tail.strip_prefix("https://").or_else(|| tail.strip_prefix("http://"));
        rest = &rest[i + 4..];
        let Some(after) = after else { continue };
        let Some(hostport) = ["localhost:", "127.0.0.1:", "0.0.0.0:", "[::1]:", "[::]:"].iter().find_map(|h| after.strip_prefix(h)) else { continue };
        let digits = hostport.bytes().take_while(u8::is_ascii_digit).count();
        let Ok(port) = hostport[..digits].parse::<u16>() else { continue };
        if port == 0 {
            continue;
        }
        // The path runs to whitespace, a quote, a bracket or an escape.
        let path: String = hostport[digits..].chars().take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | '\u{1b}' | '\u{7}')).collect();
        let path = path.trim_end_matches(['.', ',', ';']);
        let path = if path.starts_with('/') { path.to_owned() } else { "/".to_owned() };
        return Some(format!("http://127.0.0.1:{port}{path}"));
    }
    None
}

/// Where the Viewer shows `local` (a `local_url`) through Cove's server: its
/// /port/ proxy, RStudio Server's /p/ and Positron's /proxy/.
pub fn port_address(local: &str) -> Option<String> {
    let rest = local.strip_prefix("http://127.0.0.1:")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let port: u16 = rest[..digits].parse().ok()?;
    let path = &rest[digits..];
    Some(format!("/port/{port}{}", if path.is_empty() { "/" } else { path }))
}

/// One line of a console transcript.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    /// What was typed (or sent from the source pane), prompt included.
    Input,
    Output,
    Warning,
    Error,
    /// The IDE speaking: kernel started, restarted, exited.
    System,
}

/// One object in the kernel's global environment (the Environment pane).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvRow {
    pub name: String,
    pub class: String,
    pub value: String,
}

/// A kernel as the machine sees it after `since`.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct KernelView {
    pub lines: Vec<Line>,
    /// Index of the next transcript line — the next poll's `since`.
    pub next: usize,
    pub busy: bool,
    pub alive: bool,
    /// "R 4.6.1 · env/r4.6_py3.13-release", once the kernel has said.
    pub banner: String,
    pub env: Vec<EnvRow>,
    /// How many plots the kernel has drawn (fetch one with `Query::Plot`).
    pub plots: usize,
    /// The kernel's working directory.
    pub cwd: String,
    /// The shell kernel's environment as of its last command, as a file a
    /// bash can source (kernel.rs DRIVER_SH save_env); "" for the others.
    #[serde(default)]
    pub env_file: String,
    /// The last object shown in the data viewer, and how many have been shown
    /// (a new one opens a viewer tab).
    #[serde(default)]
    pub table: Option<TableView>,
    #[serde(default)]
    pub tables: u64,
    /// The last thing R handed its viewer (`options(viewer=)`, htmlwidgets,
    /// `shiny.launch.browser`) as a Viewer address, and how many it has handed.
    #[serde(default)]
    pub view: String,
    #[serde(default)]
    pub views: u64,
    /// The session is waiting for console input while running something: R's
    /// `Browse[1]> ` (browser(), debug(), debugonce()), pdb's `(Pdb) `, or a
    /// readline()/input() prompt. What is typed then goes to it, as in
    /// RStudio's console.
    #[serde(default)]
    pub prompt: String,
    /// Which debugger holds that prompt: "R", "Python" or "".
    #[serde(default)]
    pub debug: String,
    /// Where R's debugger is stopped: the file ("" for code typed in the
    /// console), the line, and the stopped function's source from line
    /// `debug_from` on - what the editor shows when there is no file.
    #[serde(default)]
    pub debug_file: String,
    #[serde(default)]
    pub debug_line: usize,
    #[serde(default)]
    pub debug_from: usize,
    #[serde(default)]
    pub debug_src: Vec<String>,
}

/// A data frame (R data.frame / tibble / matrix, pandas DataFrame, numpy
/// 2-D array) as the data viewer shows it: at most `ROWS` rows.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableView {
    pub name: String,
    pub nrow: usize,
    pub ncol: usize,
    pub cols: Vec<String>,
    /// Each column's type (R class, pandas dtype).
    pub types: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl TableView {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // native only (kernel.rs / stack.rs)
    pub const ROWS: usize = 1000;
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct PlotData {
    pub png_b64: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub dir: bool,
    pub bytes: u64,
    /// Last modified, seconds since the epoch (UTC); 0 if unknown.
    #[serde(default)]
    pub modified: i64,
}

/// Which starters a person who is not an admin may begin a project with, or
/// convert one to (operator, 2026-12-01: "to accommodate increased traffic ...
/// logged in users only being able to start with a react site ... Admins will
/// still be able to create any framework type ... the open source version
/// doesnt have any limits (outside of what an admin of the platform can set)").
/// The same rule lets a group keep to the frameworks it knows how to support.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct StarterPolicy {
    /// The starter ids (starters.rs) allowed; None = any. A server with no
    /// /etc/cove/starters.json, and the desktop app, have no limit.
    #[serde(default)]
    pub allowed: Option<Vec<String>>,
    /// The asker is an admin: starts anything, and may change the list.
    #[serde(default)]
    pub admin: bool,
    /// Answered by a Cove server with sign-in, where the list can be set.
    #[serde(default)]
    pub server: bool,
    /// The asker is named in the file's `unrestricted` list: starts and
    /// converts with any framework, and is no admin for anything else.
    #[serde(default)]
    pub unrestricted: bool,
    /// The usernames the limit does not apply to; sent to admins only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unrestricted_users: Option<Vec<String>>,
    /// Where the asker's new projects go: `<username>.ndexr.io` for someone
    /// who is not an admin on ndexr's platform, None elsewhere (operator,
    /// 2026-12-01: "it should be under their username's subdomain whenever
    /// creating a new project" - a person's fire-indicators.ndexr.io answered
    /// 404). The name picker offers it first; the server refuses a name
    /// under neither it nor one of the person's own domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
}

/// rtk in one project (Query::ProjectRtk).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RtkProject {
    pub host: String,
    pub on: bool,
    /// The asker may change it (an admin, on a server people sign in to).
    pub can_set: bool,
}

impl StarterPolicy {
    /// The list applies to the asker.
    pub fn limits(&self) -> bool {
        !self.admin && !self.unrestricted && self.allowed.is_some()
    }
    pub fn allows(&self, starter: &str) -> bool {
        !self.limits() || self.allowed.as_ref().is_some_and(|a| a.iter().any(|s| s == starter))
    }
}

/// One domain: a folder named for its host (`blog.ndexr.io`), whose
/// `module.r` the platform serves live at https://<host>/.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Converted {
    pub domain: DomainInfo,
    /// Where the app it was now is, from the project's root: .cove/was/shiny-1763860000.
    pub was: String,
    /// What it was: its framework, or its language.
    pub from: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomainInfo {
    pub host: String,
    pub path: String,
    /// CONTEXT.md's title line, if it has one.
    #[serde(default)]
    pub title: String,
    /// What the site is called for its visitors, from .cove/site/site.json
    /// (2026-11-30: "less framework and more whatever the site is for"); ""
    /// when it has none or only the starter's placeholder.
    #[serde(default)]
    pub site_name: String,
    /// It has its own icon (.cove/site/icon-64.png): Query::SiteIcon gets it.
    #[serde(default)]
    pub site_icon: bool,
    /// Has a module.r: there is a site to view.
    #[serde(default)]
    pub module: bool,
    /// What serves https://<host>/, from its nginx.conf: "module", "port:8001",
    /// "cell", "remote:…", … ("" = no nginx.conf). Set by the
    /// `# ndexr-target:` marker src/r/nginx/target.r writes, else read off
    /// the HTTPS `location /`.
    #[serde(default)]
    pub target: String,
    /// The environment its `.ndexr-env` names ("" = none): the one it runs in
    /// whoever opens it (envs.rs; RStudio's project `RVersion`).
    #[serde(default)]
    pub env: String,
    /// What kind of application answers https://<host>/ (host.rs app_kind):
    /// "shiny" (its module.r, on the platform or in the owner's cell),
    /// "rust" (its own Rust app - app/Cargo.toml - on a port), "process"
    /// (some other program on a port), "redirect", "" = not known. The atlas
    /// tints a domain's star by it.
    #[serde(default)]
    pub app: String,
    /// Whose it is: the owner's username, for a signed-in viewer (host.rs
    /// visible_domains); "" when not known or not signed in.
    #[serde(default)]
    pub owner: String,
    /// When its folder last changed (unix seconds): the newest modification
    /// among its top-level entries (host.rs domain_at). Orders the projects
    /// offered as recent before any has been opened here.
    #[serde(default)]
    pub modified: u64,
    /// Its language (apps.rs language: r, python, julia, rust, node; "" when
    /// nothing says).
    #[serde(default)]
    pub language: String,
    /// The environment its language runs in on this machine (host.rs
    /// language_env): env/R/…, env/Python/…, env/Julia/…, env/Rust/… or
    /// nodejs/…; "" for a language with none. A project's .ndexr-env (`env`)
    /// wins over it (operator, 2026-10-26: "make sure the environment is
    /// selected at the beginning automatically for the user").
    #[serde(default)]
    pub env_default: String,
    /// What it is built with, as the key of its mark (apps.rs framework:
    /// shiny, fastapi, react, wasm, … or its language; "" = not known).
    #[serde(default)]
    pub framework: String,
    /// An R app built from box modules (app.R imports with box::use): its
    /// agent opens on building one site that holds many apps (operator,
    /// 2026-12-09), not on the general suggestions.
    #[serde(default)]
    pub boxed: bool,
    /// When it was created (unix seconds): the registry's created_at, as
    /// host.rs visible_domains reads it; 0 = not known.
    #[serde(default)]
    pub created: u64,
}

/// An app kind as a person reads it.
pub fn app_kind_word(kind: &str) -> &'static str {
    match kind {
        "shiny" => "Shiny module",
        "rust" => "Rust app",
        "process" => "its own process",
        "redirect" => "a redirect",
        _ => "",
    }
}

/// One thing an agent run did: "text" (it said), "tool" (it ran a tool:
/// name and a one-line summary), "result" (its final answer), "error".
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentEvent {
    pub kind: String,
    pub text: String,
}

/// A run's stream since an offset.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct AgentChunk {
    pub events: Vec<AgentEvent>,
    /// Where the next poll continues.
    pub offset: u64,
    pub done: bool,
    /// The run's cost, once it reported one.
    #[serde(default)]
    pub cost: Option<f64>,
    /// Paid by the person's own plan, not the API: `cost` is then what the
    /// turns would have cost on the API, not money spent (referral #736).
    #[serde(default)]
    pub subscription: bool,
}

/// A terminal's output since an offset (`Query::Term`).
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct TermChunk {
    /// The terminal this is (the session's, when 0 was asked).
    pub id: u32,
    /// Where the next poll continues.
    pub offset: u64,
    /// Output to feed the screen: raw terminal bytes, whole characters.
    pub data: String,
    /// `data` is the whole screen as it stands: start a clean one first.
    pub reset: bool,
    pub alive: bool,
    /// Whose Claude `claude` runs on in it.
    pub note: String,
    /// The program in the terminal's foreground ("R", "vim"), "" while its
    /// shell waits at the prompt: a line typed then reaches the shell.
    #[serde(default)]
    pub running: String,
}

/// One thread of an agent: what it began with, when, how many turns. `id` is
/// the last run it holds, which is how `Query::AgentThreads` names it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct ThreadInfo {
    pub id: String,
    pub title: String,
    pub at: i64,
    pub turns: usize,
    pub current: bool,
}

/// Where a waiting message's words go in its `wrap`.
pub const QUEUE_ASK: &str = "\u{2}ASK\u{3}";

/// A message sent while a run was going, as it is to be started
/// (host/queue.rs): its words, and the prompt around them as the composer
/// would have sent it (the console's tail, the file in focus), with
/// `QUEUE_ASK` where the words go. `id` is the sender's own, so one sent
/// twice after a lost answer is one message.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueAsk {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub wrap: String,
    pub model: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
}

/// One message waiting, as the pane shows it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedAsk {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub at: i64,
    /// Its turn is being started.
    #[serde(default)]
    pub starting: bool,
    /// Why it could not be started; it stays until it is run or dropped.
    #[serde(default)]
    pub error: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueueView {
    pub asks: Vec<QueuedAsk>,
    /// What the person last picked in this thread, in any window.
    #[serde(default)]
    pub pick: Option<AgentPick>,
}

/// The model and mode picked for a project's thread; "" is not picked.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentPick {
    pub model: String,
    pub mode: String,
}

/// The answer to `Query::AgentThreads`: the threads, newest first, and for
/// "open" the turns of the one asked for.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct ThreadsView {
    pub threads: Vec<ThreadInfo>,
    #[serde(default)]
    pub turns: Vec<AgentTurn>,
}

/// One turn of a domain thread: what was asked, and what came back.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct AgentTurn {
    pub id: String,
    pub prompt: String,
    pub events: Vec<AgentEvent>,
    pub done: bool,
    /// Who sent it, when that was someone other than the person looking - a
    /// site admin's Exec working in their site (request #176, 2026-11-01:
    /// "the ui just looks as if I ran it"). Empty: the viewer's own.
    #[serde(default)]
    pub by: String,
    /// When it was sent, Unix seconds (its prompt file's time); 0 unknown.
    /// Shown beside it (operator, 2026-11-09: "timestamp visible on threads").
    #[serde(default)]
    pub at: i64,
    /// The agent that answered it, when the thread is not on Claude Code
    /// alone ("Codex", "Gemini CLI"): a thread may move between agents
    /// (host/localagent.rs handoff), and each turn says who it was.
    #[serde(default)]
    pub agent: String,
}

/// One folder or file in a project's tree (host/tree.rs), in depth-first
/// order: `path` from the root, '/'-joined; a folder's `bytes` and `files`
/// are everything under it. `link`: a linked folder, listed but not entered.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreeEntry {
    pub path: String,
    pub dir: bool,
    pub bytes: u64,
    #[serde(default)]
    pub files: u32,
    pub depth: u16,
    #[serde(default)]
    pub modified: i64,
    #[serde(default)]
    pub link: bool,
    /// A folder the walk had no room to read: listed, its contents not.
    /// Opening it in Tree reads it.
    #[serde(default)]
    pub unread: bool,
    /// Something under this folder was not read, so `bytes` and `files` are
    /// at least that much.
    #[serde(default)]
    pub partial: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TreeView {
    /// The absolute folder walked.
    pub root: String,
    pub entries: Vec<TreeEntry>,
    pub bytes: u64,
    pub files: u32,
    /// More than host/tree.rs MAX entries: some folders are left unread.
    pub cut: bool,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Listing {
    /// The absolute folder listed (after resolving ~ and ..).
    pub path: String,
    pub entries: Vec<DirEntry>,
}

/// What a job asks Slurm for (the Jobs tab's form; host/slurm.rs writes it
/// into the batch script). Zero memory or minutes: the partition's default.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobSpec {
    pub name: String,
    /// Shell, run in the project's folder: `Rscript fit.R`, `python run.py`.
    pub command: String,
    /// The modules it runs in, as Lmod loads them, the environment first
    /// ("env/r4.6_py3.13-release GDAL/3.10.0"). Empty: `lang` decides, as
    /// it did before modules were picked (jobs submitted before 2026-12-04).
    #[serde(default)]
    pub modules: String,
    /// "r", "python" or "julia" loads that language's stack; "shell" none.
    /// Read only when `modules` is empty.
    pub lang: String,
    pub partition: String,
    pub cpus: u32,
    pub mem_gb: u32,
    pub minutes: u32,
    /// GPUs asked for (`--gres=gpu:<n>`); 0: none.
    #[serde(default)]
    pub gpus: u32,
}

/// A submitted job as `.cove/run/jobs/<id>.json` keeps it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub spec: JobSpec,
    /// Unix seconds.
    pub submitted: u64,
    /// The project's commit when it was submitted, "+dirty" when files had
    /// changed since: what the result came from (docs/vision.md §11). Empty
    /// for a project that is not a git repository, and for older records.
    #[serde(default)]
    pub commit: String,
}

/// A job as the Jobs tab shows it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct SlurmJob {
    pub rec: JobRecord,
    /// Slurm's word: PENDING, RUNNING, COMPLETED, FAILED, CANCELLED,
    /// TIMEOUT, OUT_OF_MEMORY; ENDED when nothing says how.
    pub state: String,
    /// Why it waits (Resources, Priority), while pending.
    pub reason: String,
    pub elapsed: String,
    pub limit: String,
    pub nodes: String,
    pub exit: Option<i32>,
    /// Its log's path; empty before the job has written one.
    pub out: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Partition {
    pub name: String,
    pub default: bool,
    pub up: bool,
    pub time_limit: String,
    pub nodes: u32,
    /// Nodes idle or partly used.
    pub free_nodes: u32,
    /// The largest node's CPUs and memory.
    pub cpus: u32,
    pub mem_mb: u64,
    /// GPUs on its largest node (sinfo's `gpu:<n>` resource); 0: none.
    #[serde(default)]
    pub gpus: u32,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Slurm {
    pub here: bool,
    pub why: String,
    pub partitions: Vec<Partition>,
    /// Newest first.
    pub jobs: Vec<SlurmJob>,
}

/// A command run on a schedule, as `.cove/schedules.json` keeps it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// Shell, run in the project's folder.
    pub command: String,
    /// Loaded first, as a job's (`JobSpec::modules`).
    #[serde(default)]
    pub modules: String,
    /// Five cron fields, read in `zone` ("Europe/Paris").
    pub when: String,
    pub zone: String,
    /// Ended after this long; 0: a day.
    #[serde(default)]
    pub minutes: u32,
    pub on: bool,
    /// Failures are said to the person's alert address.
    #[serde(default)]
    pub alert: bool,
}

/// One run: `ended` 0 while it goes. Unix seconds.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRun {
    pub at: i64,
    #[serde(default)]
    pub ended: i64,
    /// None: it never started, or was cut off (`note` says which).
    #[serde(default)]
    pub exit: Option<i32>,
    /// "schedule", "late" (due while the machine was off) or "you".
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub note: String,
    /// What was run, and the project's commit then, as a job's record.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub modules: String,
    #[serde(default)]
    pub commit: String,
    /// What came of its alert, when there was one.
    #[serde(default)]
    pub alert: String,
    /// `at` by the schedule's clock; filled in for the page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

impl ScheduleRun {
    pub fn good(&self) -> bool {
        self.exit == Some(0)
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub spec: Schedule,
    /// Its next time, by its own clock; empty when it is off.
    pub next: String,
    /// Why it can never run: a time or zone that cannot be read.
    pub wrong: String,
    pub going: bool,
    /// Newest first.
    pub runs: Vec<ScheduleRun>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Schedules {
    pub rows: Vec<ScheduleRow>,
    /// This machine runs them (the person made or allowed them here).
    pub looked: bool,
    /// The machine's own time zone.
    pub zone: String,
    /// The host alerts go to; empty: nowhere.
    pub alerts: String,
}

/// sbatch's answer: the job's id, and anything Slurm said about the request
/// (a clamped size, from the cluster's submit policy).
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Submitted {
    pub id: String,
    pub note: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct FileText {
    pub path: String,
    pub text: String,
}

/// The modules the picker offers, newest first within each family.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Modules {
    /// env/r4.6_py3.13-release — an R, a Python and a site library together.
    pub env: Vec<String>,
    pub r: Vec<String>,
    pub python: Vec<String>,
    /// Every other module, to layer on top of the env (GDAL, CmdStan …).
    #[serde(default)]
    pub other: Vec<String>,
    /// The use.sh they were listed through, or why there is none.
    pub source: String,
}

/// One problem a tool found: 1-based line and column, as the tool said it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    /// error, warning, info or style.
    pub severity: String,
    pub message: String,
    /// The tool's own code for it (E0425, TS2322, object_name_linter), or "".
    #[serde(default)]
    pub code: String,
    /// The tool that said it.
    #[serde(default)]
    pub source: String,
    /// The file it is in, relative to the project, when the tool checked more than one.
    #[serde(default)]
    pub file: String,
}

/// What one tool did (host/toolchain.rs): `ok` is the tool's own verdict
/// (exit status, or no error-level diagnostic), `missing` says why there is
/// no tool for the role at all.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRun {
    pub ok: bool,
    pub tool: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
    /// The end of what it printed, for a failure the parser could not read.
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub missing: Option<String>,
    #[serde(default)]
    pub seconds: f32,
}

/// One role in a language's toolchain: the tool, or why there is none.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRole {
    pub role: String,
    pub tool: String,
    #[serde(default)]
    pub missing: Option<String>,
}

/// A file's toolchain, as Query::Toolchain answers it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Toolchain {
    pub language: String,
    pub name: String,
    pub project: String,
    pub modules: String,
    pub roles: Vec<ToolRole>,
}

/// Completions for a word: where it starts in the line (characters) and
/// what may replace it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Completion {
    pub start: usize,
    pub items: Vec<String>,
    /// Beside each item, what it is (rust-analyzer's type or signature);
    /// empty when the language says nothing more.
    #[serde(default)]
    pub detail: Vec<String>,
}

/// An R name, as the editor shows it on hover, in argument hints and when it
/// goes to it (Query::RIntel). `path` is empty for a package's name.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Intel {
    pub path: String,
    /// 1-based; 0 when not known.
    pub line: usize,
    pub name: String,
    /// `ui_app(id, request)`, or `shiny::tags` for a package's.
    pub signature: String,
    /// The roxygen block's first line.
    #[serde(default)]
    pub title: String,
    /// Each formal, with its @param words ("" without).
    #[serde(default)]
    pub params: Vec<(String, String)>,
    /// Where it comes from: "this file", "r/app", "shiny".
    #[serde(default)]
    pub from: String,
}

/// The machine's settings. Empty means "not chosen yet": the app asks.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Where the kernels start and the Files pane opens. Empty: home.
    #[serde(default)]
    pub project_dir: String,
    /// Where new projects are made, each in a folder of its own (host.rs
    /// `projects_root`). Empty: ~/.cove/projects - a hidden folder, so a
    /// person's home is left as it was (operator, 2026-11-20: "~/domains seems
    /// too intrusive on someones box, we can put them in a ~/. folder"). On
    /// ndexr's own servers the platform's folder decides, as before.
    #[serde(default)]
    pub projects_dir: String,
    /// More domains this Cove builds projects under, beyond the one it is
    /// reached at (SettingsView.served_as, its primary). Operator,
    /// 2026-11-21: "cove needs to be able to inherit and be aware of the
    /// domain its running on ... the main domain its on is the primary domain
    /// it builds for, and as we pass it domains it can be more streamlined".
    /// Ignored on ndexr's platform, whose names are under ndexr.io.
    #[serde(default)]
    pub domains: Vec<String>,
    /// The ONE Lmod module the whole IDE runs in - R, Python and the shell
    /// alike ("" = the R / python3 on PATH, the shell on the bare stack).
    /// Operator, 2026-10-13: "a module switcher in the main top panel not
    /// hidden and one at a time for the whole ide not per language" - an env/
    /// module brings an R, a Python and a site library together, so one pick
    /// keeps R, reticulate's Python, the shell and a render on one stack.
    #[serde(default)]
    pub module: String,
    /// A stack built or copied to a folder of its own (one with use.sh, or
    /// <triple>/use.sh), used instead of the CVMFS mount. "" = /opt/ndexr/stack,
    /// else ~/.ndexr/stack, else none: R, Python and the shell from PATH
    /// (operator, 2026-10-19: "cove to work without a connection to ndexr as
    /// a standalone ide ... local with the languages without cvmfs, a local
    /// cvmfs build, or a connection to the server").
    #[serde(default)]
    pub stack_dir: String,
    /// Which stack modules come from (host/stacks.rs): "" the first one
    /// mounted, else "ndexr", "eessi" or "computecanada" (operator,
    /// 2026-11-26: consume the ndexr, EESSI or Compute Canada stack through
    /// `ml`). Mirrored to ~/.config/ndexr/cove-stack for projects' env.sh.
    #[serde(default)]
    pub stack_source: String,
    /// Airgap mode (operator, 2026-11-13: "cove.ndexr.io should have airgap
    /// mode"): Cove asks nothing of the network - no update checks, no
    /// software catalog fetch, no ndexr sign-in - and the stack is a copy on
    /// this machine (`stack_dir`), never CVMFS or a download.
    #[serde(default)]
    pub airgap: bool,
    /// May a failed stack build or setup send an anonymous report to ndexr
    /// (operator, 2026-11-14: "cove should ask the user if we can send back
    /// anonymous statistics about the build to improve the service and send
    /// those errors when they come up to requests"). None = not asked yet;
    /// asked once (app.rs report_consent). Yes passes `--report-errors` to the
    /// CLI, which files each failure as an anonymous request (crate
    /// telemetry.rs). Never sent in airgap mode.
    #[serde(default)]
    pub report: Option<bool>,
    /// A model server that speaks the OpenAI API (llama-server, vLLM,
    /// Ollama ...), its base URL: its models join the agent's picker
    /// (host/localagent/models.rs). Empty: the server's COVE_MODELS_URL.
    #[serde(default)]
    pub models_url: String,
    /// Read from settings saved before the one module, never written: the
    /// first of them that is set becomes `module` (`one_module`).
    #[serde(default, skip_serializing)]
    pub r_module: String,
    #[serde(default, skip_serializing)]
    pub py_module: String,
    #[serde(default, skip_serializing)]
    pub sh_module: String,
    /// The person's own CVMFS client settings; the repository, servers and
    /// keys come from us and are not settings.
    #[serde(default)]
    pub cvmfs: CvmfsSettings,
    /// How often, in seconds (1-3), the open files and the Files folder are
    /// checked for changes on disk (operator, 2026-10-14: "up to every three
    /// seconds (refresh rate in settings)"). 0 - never set - is 3.
    #[serde(default)]
    pub refresh_secs: u8,
    /// The answer to a setup question about Bedrock access (#957), asked
    /// 2026-11-29 to 2026-12-04 and since replaced by the Bedrock row's AWS
    /// sign-in. Kept so cove.json files that hold it still read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bedrock_access: String,
    /// How Cove looks and opens for this person (setup's Personalize), here
    /// rather than in the browser's storage so it follows them to any
    /// browser and the desktop (operator, 2026-11-29).
    #[serde(default)]
    pub look: Look,
}

/// The person's look: theme, colour vision, layout and the view Cove opens
/// in, and when they last confirmed it. Plain names, not the UI's types, so
/// this contract depends on nothing drawn; app.rs reads them back.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// setup::ThemePref by its name ("Dark", "Nord"); "" = never set.
    pub theme: String,
    /// theme::Vision by its name ("Standard", "RedGreen", "BlueYellow").
    pub vision: String,
    /// ide::sidebar::NavPrefs as it serializes; null = never set.
    pub nav: serde_json::Value,
    /// The view Cove opens in: "workspace", "sites", "builds", "atlas" or
    /// "account"; "" = workspace.
    pub view: String,
    /// When the person last saw or confirmed these (Unix seconds); 0 = never.
    pub reviewed_at: u64,
}

impl Look {
    /// A week since they last looked: the weekly review opens.
    pub const EVERY: u64 = 7 * 24 * 3600;

    pub fn due(&self, now: u64) -> bool {
        now.saturating_sub(self.reviewed_at) >= Self::EVERY
    }
}

impl Settings {
    /// Seconds between checks for changed files (`refresh_secs`, 1-3; 3 unset).
    pub fn refresh_every(&self) -> f64 {
        match self.refresh_secs {
            n @ 1..=3 => n as f64,
            _ => 3.0,
        }
    }

    /// The module every kernel starts in; the same for each language.
    pub fn module(&self, lang: Lang) -> &str {
        // Julia's own environment when the project's is one (env/Julia/…:
        // Julia with its package set); an R/Python environment carries no
        // Julia, so then the stack's own module.
        if lang == Lang::Julia && !self.module.split_whitespace().next().is_some_and(|m| m.starts_with("env/Julia/")) {
            return "Julia";
        }
        &self.module
    }

    /// Settings saved per language (before 2026-10-13) as one module: R's
    /// pick, else Python's, else the shell's.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // native only (host.rs)
    pub fn one_module(mut self) -> Self {
        if self.module.trim().is_empty() {
            self.module = [&self.r_module, &self.py_module, &self.sh_module].into_iter().find(|m| !m.trim().is_empty()).cloned().unwrap_or_default();
        }
        self.r_module.clear();
        self.py_module.clear();
        self.sh_module.clear();
        self
    }
}

/// What the person may set on their CVMFS client (operator, 2026-10-13: "allow
/// them to set up settings for cvmfs ... the environment will come from us").
/// Empty = the client's own default. Written to the repository's .local file,
/// the client's standard override (config.d/stack.ndexr.io.local).
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CvmfsSettings {
    /// CVMFS_HTTP_PROXY: "DIRECT", or proxies in CVMFS's own syntax
    /// (`http://p1:3128|http://p2:3128;DIRECT`).
    #[serde(default)]
    pub proxy: String,
    /// CVMFS_CACHE_BASE: where the client caches what it read (absolute).
    #[serde(default)]
    pub cache_base: String,
    /// CVMFS_QUOTA_LIMIT in MB ("" = the client's default).
    #[serde(default)]
    pub quota_mb: String,
}

impl CvmfsSettings {
    /// Each value reaches a root-owned config file, so only what CVMFS itself
    /// accepts goes through.
    pub fn check(&self) -> Result<(), String> {
        let p = self.proxy.trim();
        if !p.is_empty() && !p.chars().all(|c| c.is_ascii_alphanumeric() || ".:/_-|;@[]".contains(c)) {
            return Err(format!("not a CVMFS proxy list: {p}"));
        }
        let c = self.cache_base.trim();
        if !c.is_empty() && (!c.starts_with('/') || c.contains("..") || !c.chars().all(|ch| ch.is_ascii_alphanumeric() || "/._-".contains(ch))) {
            return Err(format!("the cache folder must be a plain absolute path: {c}"));
        }
        let q = self.quota_mb.trim();
        if !q.is_empty() && q.parse::<u64>().map_or(true, |n| !(1000..=100_000_000).contains(&n)) {
            return Err(format!("the cache size is in MB, 1000 or more: {q}"));
        }
        Ok(())
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // native only (kernel.rs / stack.rs)
    pub fn is_empty(&self) -> bool {
        self.proxy.trim().is_empty() && self.cache_base.trim().is_empty() && self.quota_mb.trim().is_empty()
    }
}

/// The settings, whether the person has chosen them, and good choices to offer.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct SettingsView {
    pub settings: Settings,
    /// False until saved once — the app asks before it acts.
    pub chosen: bool,
    /// The stack every module comes from (operator, 2026-10-13: the IDE is
    /// coupled to our CVMFS distribution - no stack folder to choose).
    #[serde(default)]
    pub stack: StackView,
    /// This server is ndexr's own platform (its checkout is here): new
    /// projects are ndexr.io names, registered and routed by its provisioner.
    /// Anywhere else - a desktop, a person's own server - they are named
    /// under `settings.domain` and start where they are.
    #[serde(default)]
    pub platform: bool,
    /// The person's own ndexr domain, `<username>.ndexr.io` (host.rs
    /// `names_under`): their new projects are named under it, in a browser, a
    /// cell and a signed-in desktop alike. Empty for the operator, who names
    /// sites straight under ndexr.io, and where there is no ndexr account.
    #[serde(default)]
    pub under: String,
    /// The name this Cove's server is reached at (the request's Host, or the
    /// proxy's X-Forwarded-Host): cove.example.org. Empty when reached by an
    /// address or as localhost.
    #[serde(default)]
    pub served_as: String,
    /// The STACKS this machine has mounted, by key, and the one in use.
    #[serde(default)]
    pub stacks_here: Vec<String>,
    #[serde(default)]
    pub stack_in_use: String,
}

impl SettingsView {
    /// The first of `domains`, "" when there is none.
    pub fn primary(&self) -> String {
        if self.under.is_empty() { primary_domain(&self.served_as) } else { self.under.clone() }
    }

    /// The domains new projects are named under, the primary first: the
    /// person's own at ndexr (`under`), else the one this Cove is reached at
    /// (`primary_domain`), then those passed in Settings.domains. Empty: none
    /// - names are `<name>.localhost`.
    pub fn domains(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for d in std::iter::once(self.primary()).chain(self.settings.domains.iter().cloned()) {
            let d = d.trim().trim_matches('.').to_ascii_lowercase();
            if !d.is_empty() && !out.contains(&d) {
                out.push(d);
            }
        }
        out
    }
}

/// The domain a Cove reached at `host` builds for: cove.example.org builds
/// example.org's projects, as cove.ndexr.io does ndexr.io's; a two-label name
/// is its own. An address, a bare name or localhost is no domain ("").
pub fn primary_domain(host: &str) -> String {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(h.as_str(), |(n, _)| n).to_owned();
    let labels: Vec<&str> = h.split('.').filter(|l| !l.is_empty()).collect();
    let numeric = labels.iter().all(|l| l.chars().all(|c| c.is_ascii_digit()));
    if labels.len() < 2 || numeric || h.contains(':') || labels.last() == Some(&"localhost") {
        return String::new();
    }
    if labels.len() >= 3 { labels[1..].join(".") } else { labels.join(".") }
}

/// Where this computer's Cove gets the ndexr stack - asked until chosen,
/// whatever else was skipped (operator, 2026-11-14: "the user is still not
/// asked if they would like to install the stack locally, consume the stack
/// locally, or log in to use the remote stack versions - all three must be
/// allowed and for the user to choose which mode").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackMode {
    /// Built or copied onto this computer (~/.ndexr/stack, or a folder with
    /// use.sh): works with no connection to ndexr.io.
    Installed,
    /// stack.ndexr.io over CernVM-FS, mounted at /opt/ndexr/stack.
    Cvmfs,
    /// Signed in: Cove runs on the person's cell and uses the stack there.
    Remote,
}

impl StackMode {
    pub const ALL: [StackMode; 3] = [StackMode::Installed, StackMode::Cvmfs, StackMode::Remote];

    pub fn key(self) -> &'static str {
        match self {
            StackMode::Installed => "installed",
            StackMode::Cvmfs => "cvmfs",
            StackMode::Remote => "remote",
        }
    }

    pub fn parse(s: &str) -> Option<StackMode> {
        StackMode::ALL.into_iter().find(|m| m.key() == s.trim())
    }

    /// As the status bar says it.
    pub fn words(self) -> &'static str {
        match self {
            StackMode::Installed => "Stack · installed here",
            StackMode::Cvmfs => "Stack · CernVM-FS here",
            StackMode::Remote => "Stack · remote, on your cell",
        }
    }
}

/// The stack installed on this machine and the build making it (operator,
/// 2026-11-14: "installed local must have tools for monitoring the local
/// install through the packages/builds sections"). Everything here is read
/// from the build's own files (`ndexr stack up --dir`: .build/up.json, up.log,
/// up.timeline.json) and the stack's module tree.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct LocalInstall {
    /// The folder the build writes to (~/.ndexr/stack).
    pub dir: String,
    /// The stack in use and whether it is this folder.
    pub root: String,
    pub root_is_dir: bool,
    /// starting · running · waiting · done · failed · stopped, or "" - never built.
    pub state: String,
    /// The step now (kit, prefix, ndexr-cli, suite, cove, packages) and all of them.
    pub step: String,
    pub steps: Vec<String>,
    pub started: i64,
    pub finished: i64,
    pub rc: Option<i64>,
    /// The supervisor is alive (up.pid names a live process).
    pub alive: bool,
    /// Timeline counts, and the steps running, failed and newest.
    pub done: usize,
    pub failed: usize,
    pub running: Vec<LocalStep>,
    pub failures: Vec<LocalStep>,
    pub recent: Vec<LocalStep>,
    /// The log's last lines.
    pub tail: Vec<String>,
    /// Modules installed in the stack in use (name/version), newest first by name.
    pub modules: Vec<String>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct LocalStep {
    pub kind: String,
    pub name: String,
    pub version: String,
    pub status: String,
    pub started: i64,
    pub finished: i64,
}

/// The ndexr stack as this machine sees it: stack.ndexr.io on CVMFS, mounted
/// at /opt/ndexr/stack. `revision` is the catalog revision the client is on;
/// the client follows new ones by itself.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct StackView {
    pub root: String,
    pub repo: String,
    pub revision: String,
    /// The client's last "switched to catalog revision N" line.
    pub updated: String,
    /// Platforms published under the root, and whether this machine's is there.
    pub triples: Vec<String>,
    pub mine: String,
    pub ok: bool,
    /// The Gentoo Prefix of this machine's platform, the ground every module
    /// stands on (`<root>/<triple>/prefix/<triple>`).
    #[serde(default)]
    pub prefix: String,
    /// The CVMFS client on this machine: installed, and its effective
    /// configuration for the repository (`cvmfs_config showconfig`).
    #[serde(default)]
    pub client: bool,
    #[serde(default)]
    pub config: Vec<ConfigLine>,
    /// The values the person's settings last wrote to the client, if any.
    #[serde(default)]
    pub local: CvmfsSettings,
    /// How a setup or apply would get root here: "sudo" (no password),
    /// "pkexec" (one desktop prompt), or "" (it cannot - the command to run
    /// by hand is shown instead).
    #[serde(default)]
    pub root_by: String,
    /// The command that sets the stack up, for someone doing it by hand.
    #[serde(default)]
    pub setup_cmd: String,
    /// Why the stack cannot come to this machine at all (macOS, Windows).
    #[serde(default)]
    pub unsupported: String,
    /// Where "build it here" puts the stack (~/.ndexr/stack, which
    /// stack_root finds by itself once its use.sh is there).
    #[serde(default)]
    pub build_dir: String,
    /// A build there has been started (`<build_dir>/.build/up.json`).
    #[serde(default)]
    pub building: bool,
}

/// One effective CVMFS parameter and the file it came from.
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigLine {
    pub key: String,
    pub value: String,
    pub from: String,
}

/// Where a Start has got to, in words, read off its job's output and the
/// machine's state (operator, 2026-10-18: "it also isnt very gratifying when
/// i click on start for build machines, not sure exactly what is happening or
/// if they started"). Start is `ndexr aws server start`, then ssh once it has
/// an address, wait for its bootstrap, `ndexr update`, then `ndexr stack up`
/// (boxes.rs). Returns (what it is doing, finished, failed).
pub fn start_phase(job: &JobView, b: Option<&BoxView>) -> (String, bool, bool) {
    let has = |s: &str| job.lines.iter().any(|l| l.contains(s));
    let last = job.lines.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("").chars().take(120).collect::<String>();
    // Not a start (boxes.rs `act` names it "<server>: <verb>"): its own words.
    let verb = job.what.rsplit(": ").next().unwrap_or("");
    if !matches!(verb, "kick off" | "up") {
        let (doing, did) = match verb {
            "stop build" | "down" => ("Stopping the build", "Build stopped"),
            "shut down" | "shutdown" => ("Shutting the machine down", "Machine shut down - its disk is kept"),
            _ => ("Terminating the machine", "Machine terminated"),
        };
        return match job.ok {
            Some(false) => (format!("Did not work: {last}"), true, true),
            Some(true) => (did.into(), true, false),
            None => (doing.into(), false, false),
        };
    }
    if job.ok == Some(false) {
        return (format!("Did not start: {last}"), true, true);
    }
    if let Some(b) = b.filter(|b| b.state == "running") {
        let step = if b.steps > 0 && !b.step.is_empty() { format!(" · step {} of {}, {}", b.step_index, b.steps, b.step) } else { String::new() };
        return (format!("Building{step}"), true, false);
    }
    if has("[ndexr up]") {
        return ("The build has begun on the machine".into(), false, false);
    }
    if has("is now ndexr") || has("ndexr update") || has("==> installed") {
        return ("Updating ndexr on the machine".into(), false, false);
    }
    let ip = job.lines.iter().find_map(|l| l.split_whitespace().find(|w| {
        let p: Vec<&str> = w.trim_matches(|c: char| !c.is_ascii_digit() && c != '.').split('.').collect();
        p.len() == 4 && p.iter().all(|x| !x.is_empty() && x.parse::<u8>().is_ok())
    }).map(|w| w.trim_matches(|c: char| !c.is_ascii_digit() && c != '.').to_owned()));
    if let Some(ip) = ip {
        return (format!("Machine is up at {ip} - waiting for it to finish booting"), false, false);
    }
    if job.running {
        return ("Asking AWS to start the machine".into(), false, false);
    }
    (if last.is_empty() { "Sent".into() } else { last }, job.ok.is_some(), false)
}

/// The machine Cove runs on, for an admin's header chip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vitals {
    /// Busy share of every core since the last ask, 0-100.
    pub cpu_pct: f64,
    /// Memory in use (total less available), 0-100.
    pub mem_pct: f64,
    /// The root filesystem: bytes free and in all.
    pub disk_free: u64,
    pub disk_total: u64,
    pub cores: u32,
    /// Swap in use, 0-100; None where the machine has none.
    pub swap_pct: Option<f64>,
    /// Its NVIDIA cards by name, as the driver lists them; empty: none seen.
    pub gpus: Vec<String>,
}

/// One build machine as Builds shows it to an admin.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxView {
    pub server: String,
    pub role: String,
    pub stem: String,
    pub arch: String,
    pub instance: String,
    /// running · stale · done · failed · off · terminated · starting · unknown
    pub state: String,
    /// The `ndexr stack up` step it is on, and where in the run.
    pub step: String,
    pub step_index: i64,
    pub steps: i64,
    /// It has an address: on, and billing.
    pub up: bool,
    /// Seconds since its log last grew.
    pub quiet_s: i64,
}

/// One saved version of a project: its commit, when (unix seconds), whose,
/// and what changed in a line.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    pub sha: String,
    pub when: i64,
    pub author: String,
    pub message: String,
}

/// A project's versions running side by side (Query::AppVersions).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppVersions {
    pub host: String,
    /// What `host` serves: "dev" (the working copy) or a version's short sha.
    pub serving: String,
    /// The working copy's own name while a version is promoted, else empty.
    pub dev_name: String,
    /// The most versions that may run at once, the working copy not counted.
    pub max: usize,
    pub running: Vec<RunningVersion>,
    /// What the last run or promote said (it goes on in the background).
    pub said: String,
}

/// One version running (or starting, draining, failed).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunningVersion {
    /// The commit's first 7 hex characters.
    pub ver: String,
    pub sha: String,
    /// Where it answers: `<label>--<ver>.<domain>`.
    pub name: String,
    pub port: u16,
    /// starting | up | draining | failed
    pub state: String,
    pub promoted: bool,
    pub pinned: bool,
    /// Seconds until a draining version stops.
    pub drain_left: i64,
    pub note: String,
}

/// A project's container image as ndexr reports it (`ndexr image status`,
/// A project's record (record.rs, `.cove/record.json`): the exact software
/// it ran on, read off the running app, so it can be reopened or deployed
/// later on the same artifacts. The stack's fields are the image record's
/// (ndexr image, `io.ndexr.stack.*`), so a project and its image say it alike.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectRecord {
    pub schema: u32,
    pub project: String,
    pub recorded_at: String,
    pub recorded_by: String,
    pub source: RecordSource,
    pub contract: RecordContract,
    pub platform: RecordPlatform,
    pub stack: RecordStack,
    /// The language module's toolchain (`foss-2024a`, `GCCcore-13.3.0`).
    pub toolchain: String,
    /// Lmod's LOADEDMODULES in the running app, in load order.
    pub modules: Vec<String>,
    /// The language's own packages the app can load, with where they came from.
    pub packages: Vec<RecordPackage>,
    /// The project's own lock files, by hash (Cargo.lock, Manifest.toml, ...).
    pub locks: Vec<RecordLock>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordSource {
    /// The project's git HEAD when recorded, and whether files differed from it.
    pub commit: String,
    pub dirty: bool,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordContract {
    pub language: String,
    pub kind: String,
    pub port: Option<u16>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordPlatform {
    pub arch: String,
    pub os: String,
    pub kernel: String,
    pub glibc: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordStack {
    pub mount: String,
    pub repository: String,
    /// The CVMFS revision (`user.revision`) the app ran against.
    pub revision: Option<String>,
    pub triple: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordPackage {
    pub language: String,
    pub name: String,
    pub version: String,
    /// The library it loads from: the stack's site library or the person's own.
    pub from: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordLock {
    pub file: String,
    pub sha256: String,
}

/// What Settings › Record shows: the saved record, and where the stack is now.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordView {
    pub record: Option<ProjectRecord>,
    /// The stack's revision on this machine now, to set beside the record's.
    pub stack_now: Option<String>,
    /// Why there is no record (a module app, nothing running), when there is none.
    pub note: String,
}

/// docs/container-images.md).
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageStatus {
    pub repository: String,
    pub building: bool,
    /// Every version ever published, newest first; none is ever overwritten.
    pub versions: Vec<ImageVersion>,
    /// The project changed since the newest version was built.
    pub changed_since: bool,
    pub needs: ImageNeeds,
    pub port: String,
    pub health: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageVersion {
    pub tag: String,
    pub digest: String,
    pub built_at: String,
    /// The project's saved version it was built from.
    pub source: String,
    pub size_bytes: u64,
    pub validated: bool,
}

/// What an image needs to run, measured when it was built - never assumed
/// from the project's type.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageNeeds {
    /// The ndexr stack mounted at /opt/ndexr/stack (CVMFS stack.ndexr.io).
    pub stack: bool,
    pub stack_revision: String,
    pub triple: String,
    pub modules: Vec<String>,
    /// ndexr's own R code, carried in the image at the revision built from.
    pub platform_r: bool,
    pub gpu: bool,
    pub services: Vec<String>,
    pub arch: String,
    /// Every host folder the image needed bound read-only to answer its
    /// health check (the stack, and the package sets when env/ modules point
    /// there). Empty from an ndexr that does not measure it: then the stack
    /// alone, when `stack`.
    pub binds: Vec<String>,
}

/// A registry login that pulls only its owner's images, until `expires_at`.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageLogin {
    pub registry: String,
    pub username: String,
    pub password: String,
    pub expires_at: String,
    pub repository: String,
}

/// One file a version changed (Query::GitChanges): `status` is git's letter
/// (A, M, D, R, C, T) or "?" for a file git does not track yet; `old` its
/// name before a rename; `added`/`removed` lines, both -1 for a binary file.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitFile {
    pub path: String,
    pub old: String,
    pub status: String,
    pub added: i64,
    pub removed: i64,
    /// Of the changes not saved yet (Query::GitStatus): "staged",
    /// "unstaged" or "untracked"; "" for a version's files.
    pub area: String,
}

/// A branch (Query::GitBranches): its name, the full sha it is at, and
/// whether it is the one checked out.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitBranch {
    pub name: String,
    pub sha: String,
    pub current: bool,
}

/// A project's row in `cove multiuser`'s supervisor (server/supervisor.rs):
/// desired "up" | "down"; state "up" | "starting" | "down" | "held" |
/// "failing" | "unknown"; starts this window; times ISO 8601 UTC.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSupervision {
    pub desired: String,
    pub state: String,
    pub restarts: i64,
    pub last_start: Option<String>,
    pub last_ok: Option<String>,
    pub last_error: Option<String>,
}

/// A project's measured progress, as its own app reports it at
/// /status.json (dream referral #1033; riemann.ndexr.io's riemann.status/1).
/// Cove reads it and draws it; it records and decides nothing.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjProgress {
    pub schema: String,
    pub objective: String,
    pub percent: f64,
    pub done: u64,
    pub items: u64,
    pub streams: Vec<ProgressStream>,
    /// (title, reason)
    pub blockers: Vec<(String, String)>,
    /// The forecast's range, e.g. ("2026-12-19", "2027-01-29"), and what it assumes.
    pub earliest: String,
    pub latest: String,
    pub assumes: String,
    /// (title, state) of each verification check, any group.
    pub checks: Vec<(String, String)>,
    pub generated_at: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressStream {
    pub stream: String,
    pub percent: f64,
    pub done: u64,
    pub items: u64,
}

impl ProjProgress {
    /// A status.json, or None when it has no `progress.percent`.
    pub fn from_json(v: &serde_json::Value) -> Option<ProjProgress> {
        let p = v.get("progress")?;
        let percent = p.get("percent")?.as_f64()?;
        let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let n = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
        let streams = p.get("by_stream").and_then(|x| x.as_array()).map(|a| a.iter().map(|b| ProgressStream { stream: s(b, "stream"), percent: b.get("percent").and_then(|x| x.as_f64()).unwrap_or(0.0), done: n(b, "done"), items: n(b, "items") }).collect()).unwrap_or_default();
        let blockers = v.get("blockers").and_then(|x| x.as_array()).map(|a| a.iter().map(|b| (s(b, "title"), s(b, "reason"))).collect()).unwrap_or_default();
        let f = v.get("forecast").cloned().unwrap_or_default();
        let est = f.get("estimate").cloned().unwrap_or_default();
        // verification: an array of checks, or an object of named arrays.
        let mut checks = Vec::new();
        let mut take = |a: &serde_json::Value| {
            for c in a.as_array().into_iter().flatten() {
                checks.push((s(c, "title"), s(c, "state")));
            }
        };
        match v.get("verification") {
            Some(serde_json::Value::Object(m)) => m.values().for_each(&mut take),
            Some(a) => take(a),
            None => {}
        }
        Some(ProjProgress { schema: s(v, "schema"), objective: s(v, "objective"), percent, done: n(p, "done"), items: n(p, "items"), streams, blockers, earliest: s(&est, "earliest"), latest: s(&est, "latest"), assumes: s(&f, "assumes"), checks, generated_at: s(v, "generated_at") })
    }
}

/// A project by the app contract (apps.rs): its app.env's language, kind
/// (port | module), port and health path; which of build.sh / up.sh / down.sh
/// it has; whether APP_HEALTH answers on APP_PORT; and whether app.env was
/// missing and this was inferred from its files.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppStatus {
    pub language: String,
    pub kind: String,
    pub port: String,
    pub health: String,
    pub running: bool,
    pub verbs: Vec<String>,
    pub inferred: bool,
    /// A build running in the folder (build.sh, cargo), by anyone: Cove's
    /// button, an agent, a terminal. Seconds it has run; None = none.
    #[serde(default)]
    pub compiling: Option<u64>,
    /// The project has build outputs to start from (target/release/app for
    /// Rust); false = Up has nothing to run until Build. Always true for
    /// languages that compile on start or not at all.
    #[serde(default)]
    pub built: bool,
    /// The person's share of the machine, from their own cgroup (limits.rs);
    /// None where nobody is limited.
    #[serde(default)]
    pub quota: Option<Quota>,
    /// Where the App pane shows a port app: a Viewer address (`/port/<n>/`,
    /// read through `Backend::viewer_url` - 127.0.0.1 on this computer, the
    /// server's or the cell's own /port/ elsewhere), or "" for the domain's
    /// public address, which ndexr's servers route to the port (apps.rs
    /// `seen_at`). One rule for all five places Cove runs, so the desktop
    /// connected to a cell and the cell in a browser show the same thing.
    #[serde(default)]
    pub seen_at: String,
    /// Where this Cove can show a port app whatever routes to it: its own
    /// /port/<n>/. On ndexr's servers App shows it there while a new site's
    /// public address is still being made (DNS, certificate, routing).
    #[serde(default)]
    pub here_at: String,
}

/// What a person may use and uses, read from their cgroup (limits.rs `mine`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quota {
    /// Bytes; 0 = no limit.
    pub memory_max: u64,
    pub memory_now: u64,
    /// Cores; 0.0 = no limit.
    pub cpus: f64,
    /// Times the kernel killed something of theirs for memory.
    pub oom_kills: u64,
}

/// A document brought in as Quarto: the .qmd written, and one plain line
/// for each thing that did not come across.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Imported {
    pub path: String,
    pub notes: Vec<String>,
}

/// A background job (stack setup, settings apply, a render) as far as it got.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct JobView {
    /// What it is: "setup", "apply", "render <file>".
    pub what: String,
    /// Its slot (host::stack::jobs): what Query::Jobs opens and stops it by.
    #[serde(default)]
    pub kind: String,
    /// When it started and ended, unix seconds; 0 = not yet.
    #[serde(default)]
    pub started: u64,
    #[serde(default)]
    pub ended: u64,
    pub running: bool,
    /// None while running; then whether it worked.
    pub ok: Option<bool>,
    pub lines: Vec<String>,
    /// A render's HTML, once written.
    #[serde(default)]
    pub output: String,
    /// Where the Viewer shows it: the server's /site/<id>/<page> (host.rs
    /// `view_address`), which serves the page with everything beside it.
    #[serde(default)]
    pub view: String,
}

impl JobView {
    /// The line that says why it failed: the first preflight item `ndexr
    /// install cvmfs` marked ✘, with the → remedy under it, else the last
    /// line. The CLI ends a failed preflight with "preflight failed - fix
    /// the ✘ items above", which said nothing about what to fix (operator,
    /// 2026-11-14, a new laptop).
    pub fn why(&self) -> String {
        let lines = &self.lines;
        match lines.iter().position(|l| l.trim_start().starts_with('✘')) {
            Some(i) => {
                let item = lines[i].trim().trim_start_matches('✘').split_whitespace().collect::<Vec<_>>().join(" ");
                match lines.get(i + 1).map(|l| l.trim()).filter(|l| l.starts_with('→')) {
                    Some(fix) => format!("{item} {fix}"),
                    None => item,
                }
            }
            // A script's own "ERROR:" line (the CVMFS stage's "[ndexr] ERROR:
            // no apt-get and no dnf/microdnf" on Gentoo) says more than the
            // diagnostics that follow it.
            // Else the last thing the job itself said, before the diagnostics
            // Cove appends after it ("--- why /opt/ndexr/stack has no use.sh",
            // stack.rs why_unmounted): report #196 (2026-11-19) headlined a
            // CernVM-FS journal warning from those diagnostics, while the
            // CLI's own last line - "could not download ... this computer's
            // DNS or network failed" - was the cause.
            None => {
                let own = &lines[..lines.iter().position(|l| l.starts_with("--- why")).unwrap_or(lines.len())];
                lines
                    .iter()
                    .find(|l| l.contains("ERROR:") || l.contains("ERROR "))
                    .or_else(|| own.iter().rev().find(|l| !l.trim().is_empty() && !l.contains("TERM environment variable not set") && !l.starts_with("Sent to ndexr") && !l.starts_with("(the report was not sent") && !l.starts_with("(not reported")))
                    .map(|l| l.trim().to_owned())
                    .unwrap_or_default()
            }
        }
    }
}

/// One proxy tried against each of our servers.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct ProxyCheck {
    pub proxy: String,
    pub server: String,
    pub ok: bool,
    /// "200 in 0.21 s", or what went wrong.
    pub said: String,
}

/// The machine the UI is driving: what is installed and who it runs as.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Probe {
    pub ndexr: Option<String>,
    pub version: Option<String>,
    pub home: String,
    pub host: String,
    pub os: String,
    /// The person's own ndexr checkout, "" when there is none. A cell's is
    /// its NDEXR_REPO_ROOT (/root), not ~/ndexr: opening ~/ndexr there
    /// failed with "500 /root/ndexr: No such file" (2026-12-17).
    #[serde(default)]
    pub ndexr_dir: Option<String>,
}

/// One shell word, single-quoted. Shared: the UI builds the commands it shows
/// (in a browser too), and the machine quotes its paths.
/// The Posit mark a host name holds, if any: Posit's trademark guidelines
/// allow none in a domain name (operator, 2026-10-29), and Cove's release
/// gate fails while one is served (onprem/compliance.py MARKS - the same
/// four words, matched the same way). Positron before Posit, so the word
/// named is the one written.
pub fn posit_mark(host: &str) -> Option<&'static str> {
    let h = host.to_ascii_lowercase();
    ["rstudio", "positron", "posit", "shiny"].into_iter().find(|m| h.contains(m))
}

/// Why a name with a Posit mark is refused, with a name that would do.
pub fn posit_mark_words(host: &str, mark: &str) -> String {
    let instead = if mark == "shiny" { "lessons" } else { "app" };
    format!("\"{mark}\" is Posit's trademark and cannot be in an ndexr address - try {}", host.to_ascii_lowercase().replace(mark, instead))
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// What can be done in Messages (Query::InboxAct).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum InboxAct {
    /// Write on request `id`'s thread: its sender or an admin.
    Post { id: i64, body: String },
    /// Move request `id`: an admin to any status; its sender to "resolved"
    /// or back to "open".
    Status { id: i64, status: String },
    /// The sender has read request `id`'s thread.
    Seen { id: i64 },
    /// Others may see that I am here, and message me first.
    Public { on: bool },
    /// Who can find me and write to me first: "private", "org" (people with
    /// my email's domain) or "public" (anyone). Public above is the old
    /// two-way switch: on = "public", off = "private".
    Findable { level: String },
    /// One privacy answer: `question` find_by | online_to | message_by |
    /// projects_to, `audience` only_me | connections | org | everyone.
    Privacy { question: String, audience: String },
    /// A direct message to `to` (a username, or "#<id>" for a group's chat): `kind` "text" (or ""), "file"
    /// (`file` carries it; body is its name) or "site" (body is a host).
    Dm {
        to: String,
        body: String,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        file: Option<Attachment>,
    },
    /// Ask `to` (a username) to connect; accepts theirs if they asked first.
    Connect { to: String },
    /// Their ask to connect: accept it, or (false) decline it - or end an
    /// accepted connection.
    Connection { with: String, accept: bool },
    /// A new group, made by me, with me in it.
    GroupNew { name: String },
    /// Invite `who`, someone I am connected with, into group `id`.
    GroupInvite { id: i64, who: String },
    /// My invitation to group `id`: take the place, or (false) turn it down.
    GroupJoin { id: i64, accept: bool },
    GroupLeave { id: i64 },
    /// Share my `domain` with a person I am connected with (`to`), or a group
    /// I am in (`group`, when not 0). `role` "use" opens it; "edit" lets them
    /// work on its files and its agent too (share_editors). "" is "use".
    Share {
        domain: String,
        #[serde(default)]
        to: String,
        #[serde(default)]
        group: i64,
        #[serde(default)]
        role: String,
    },
    /// A domain offered to me: take it, or (false) turn it down.
    ShareDecide { id: i64, accept: bool },
    /// Take back a share of mine.
    ShareRevoke { id: i64 },
}

/// Who may open a domain (Query::AppAccess).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppAccessView {
    /// public | login | owner | admin.
    pub level: String,
    /// Served by its own process on a port: the gate is in its vhost, so a
    /// change needs the app up.
    pub port: bool,
    /// What the change did, said in words ("" on a read).
    pub said: String,
}

/// One message on a request's thread.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreadMsg {
    /// Their username (an admin sees emails for people with none).
    pub who: String,
    /// "message", or "status" (body is the new status).
    pub kind: String,
    pub body: String,
    pub at: String,
    pub mine: bool,
    /// Written by an admin: the ndexr team answering.
    pub team: bool,
}

/// A request, as Messages lists it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestView {
    pub id: i64,
    /// Who sent it: username, and for an admin the email.
    pub username: String,
    pub email: String,
    pub domain: String,
    pub what: String,
    pub trying: String,
    /// open, working, resolved, wontfix.
    pub status: String,
    pub urgency: String,
    pub created: String,
    pub n_uploads: i64,
    pub mine: bool,
    /// Something new on it for whoever is looking: for the sender, a team
    /// message since they last read it; for an admin, the sender wrote last.
    pub unread: bool,
    pub messages: Vec<ThreadMsg>,
}

/// Someone to talk to: live and public, or already in a conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub username: String,
    pub live: bool,
    pub public: bool,
    /// Their messages to me I have not read.
    pub unread: i64,
    /// The last message between us, as the list shows it, and when.
    pub last: String,
    pub last_at: String,
    /// On the ndexr team: a person's requests show in their chat with them.
    pub admin: bool,
}

/// One direct message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DmView {
    pub id: i64,
    pub mine: bool,
    /// "text", "file" (body is its name, `size` its bytes) or "site" (body is a host).
    pub kind: String,
    pub body: String,
    pub size: i64,
    pub at: String,
    /// They have opened the chat since: the sender's ✓✓.
    pub read: bool,
    /// Who sent it (a group's chat has many).
    pub who: String,
}

/// Go's Recap: what changed, by kind, and all of it as one thing to say.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recap {
    pub minutes: u32,
    pub parts: Vec<RecapPart>,
    pub spoken: String,
}

/// Go's Briefing: `state` writing · recording · ready · failed; `script` from
/// recording on; `audio` (base64 mp3) only when ready.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spoken {
    pub line: String,
    /// base64 mp3; empty when `line` is.
    pub audio: String,
}

/// Go's Briefing (see above).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecapBrief {
    pub minutes: u32,
    pub state: String,
    pub script: String,
    pub audio: String,
    pub error: String,
    pub made_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecapPart {
    pub title: String,
    pub lines: Vec<String>,
}

/// An easyconfig's text and where it was read; `built` when it is the
/// installed module's own copy.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EasyconfigView {
    pub path: String,
    pub text: String,
    pub built: bool,
}

/// Where every package set is in the cycle that makes it (Query::PackageFlow,
/// pkgflow.rs): planned in the kit's manifest, built on a build machine,
/// published to S3 (repo.ndexr.io/env), synced into this host's library,
/// reached by an `env/<set>` module on CVMFS, loaded by sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PackageFlow {
    /// This host's triple, and the public repo the sets are published to.
    pub triple: String,
    pub repo: String,
    /// This machine's name, which a publish record names as `host` when the
    /// set was built and published here - on the machine that serves people.
    #[serde(default)]
    pub host: String,
    /// The CVMFS repository this host mounts: its revision, and when the kit
    /// on it was last synced - the last promotion into what `ml` loads.
    #[serde(default)]
    pub stack_revision: String,
    #[serde(default)]
    pub stack_synced: String,
    pub sets: Vec<PfSet>,
    /// The build machines and their last run (catalog.json).
    pub machines: Vec<PfMachine>,
    /// Live Cove sessions per module (an admin's view; empty otherwise).
    pub sessions: Vec<PfUse>,
    /// The asked set's packages on this host's triple.
    pub rows: Vec<PfRow>,
    /// The asked package, traced.
    #[serde(default)]
    pub trace: Option<PfTrace>,
    /// What is running now: ndexr operations on this host, and each build
    /// machine's state (builds.json).
    #[serde(default)]
    pub live: Vec<PfLive>,
    #[serde(default)]
    pub live_machines: Vec<PfLiveMachine>,
    /// Unix seconds this was read.
    pub at: i64,
}

/// One stage of one set (pkgflow.rs `stages`): `key` is planned, built,
/// published, synced, installed or cvmfs; `state` ok, behind (there, but
/// older or fewer than the stage before), gap (missing) or none (not
/// expected - a combined set has no manifest); `fix` the operation that
/// closes it, when there is one. `note` is the whole of it (hosts, hashes,
/// times) for the hover; `face` the few plain words the track shows (dream
/// #959: "ip-172-31-12-175 · 2026-11-28T22:30:19" on a card face read as
/// internals). An older server sends no `face`, and the track shows `note`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfStage {
    pub key: String,
    pub state: String,
    pub value: String,
    pub note: String,
    pub fix: String,
    #[serde(default)]
    pub face: String,
}

/// A publish record (a current.json's head): who wrote it, when, from
/// which manifest, holding how many packages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfRecord {
    pub host: String,
    pub at: String,
    pub manifest_sha256: String,
    pub packages: u32,
    pub failed: u32,
}

/// An ndexr operation running on this host now: the stage it moves
/// (built, published, synced, cvmfs), the set ("" = every set), what it is,
/// and since when (unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfLive {
    pub stage: String,
    pub set: String,
    pub what: String,
    pub pid: u32,
    pub since: i64,
}

/// A build machine as builds.json has it now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfLiveMachine {
    pub name: String,
    pub kind: String,
    pub arch: String,
    pub active: bool,
    /// What it is building, when it is.
    pub running: String,
    pub done: u32,
    pub failed: u32,
    pub total: u32,
    pub remaining_s: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfTrace {
    pub name: String,
    /// What it needs, each with the version the set holds ("" = not in it).
    pub deps: Vec<(String, String)>,
    /// What in the set needs it.
    pub needed_by: Vec<String>,
    /// The modules under the set: its language, toolchain, libraries.
    pub toolchain: Vec<String>,
    /// Its build step, when the set's timeline has one: status and when.
    pub built: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfSet {
    /// `R/4.6.1-bioc3.23`, or a combined set (`r4.6_py3.13-release`) that the
    /// stack's modules still load.
    pub set: String,
    pub language: String,
    pub module: String,
    /// The kit's manifest: its records and sha256 now ("" = no manifest).
    pub records: u32,
    pub manifest_sha256: String,
    /// What S3 serves for it, per triple.
    pub published: Vec<PfPublished>,
    /// This host's library: where, how many installed, last changed.
    pub library: String,
    pub local: u32,
    pub local_at: i64,
    /// The module file on this triple's CVMFS tree, and the variable and
    /// path through which the language finds the library at run time.
    pub module_on_stack: bool,
    pub load: String,
    /// The newest build of it (a build machine's staged publish, or a build
    /// here), and the publish this host last synchronized from.
    #[serde(default)]
    pub built: PfRecord,
    #[serde(default)]
    pub synced: PfRecord,
    /// Its six stages, judged (pkgflow.rs `stages`).
    #[serde(default)]
    pub stages: Vec<PfStage>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfPublished {
    pub triple: String,
    /// False when the repo answered nothing (not published, or unreachable).
    pub found: bool,
    pub packages: u32,
    pub published_at: String,
    pub host: String,
    pub cli_version: String,
    /// The manifest it was built from; differs from the kit's when the
    /// manifest changed after this publish.
    pub manifest_sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfMachine {
    pub name: String,
    pub arch: String,
    pub itype: String,
    pub last_end: i64,
    pub last_built: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfUse {
    pub module: String,
    pub sessions: u32,
}

/// One package of a set at each stage: the version the manifest asks for
/// ("" = pulled in as a dependency), the version S3 publishes with its
/// sha256 and size, and the version installed on this host.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PfRow {
    pub name: String,
    pub requested: String,
    pub source: String,
    pub published: String,
    pub file: String,
    pub sha256: String,
    pub size: u64,
    pub local: String,
    /// The version in the publish this host synchronized from.
    #[serde(default)]
    pub synced: String,
}

/// The path from a person's browser to an application, as this machine sees
/// it now (Query::Serving): DNS, the edge router, the on-prem host, nginx,
/// and the upstreams behind it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Serving {
    pub host: String,
    pub kernel: String,
    pub arch: String,
    pub cpus: u32,
    pub mem_total_kb: u64,
    pub mem_avail_kb: u64,
    pub load1: f32,
    /// nginx's enabled sites, and whether it answers on :443 here.
    pub vhosts: u32,
    pub nginx_up: bool,
    /// The edge router public traffic comes in through, and the state of the
    /// reverse tunnel to it (systemd's word: active, failed ...).
    pub router: String,
    pub tunnel: String,
    pub zones: Vec<Zone>,
    pub upstreams: Vec<Upstream>,
}

/// An apex domain: who answers its DNS and the address it resolves to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub apex: String,
    /// "Route 53", or the name servers' own domain; "" when none answered.
    pub dns: String,
    pub address: String,
}

/// One thing nginx hands a request to (a domain's `target`): the platform's
/// Shiny router (`module`, its replicas), a port, a cell, a remote, a
/// redirect. `up`/`of`: how many of its listeners answered here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Upstream {
    pub target: String,
    pub up: u32,
    pub of: u32,
}

/// A module of the stack built with patches applied (patches.rs,
/// /view/patches.json): every patch its install recorded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patched {
    pub name: String,
    pub version: String,
    pub patches: Vec<Patch>,
}

/// What one install was built from, read from its own `easybuild/` record,
/// with the public copies of each file (ndexr stack promote --records): the
/// upstream sources and the sha256 the build checked, the recipe as built,
/// every patch, the build log. Served at /view/record?name=<module>.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BuildRecord {
    pub name: String,
    pub version: String,
    pub triple: String,
    /// EasyBuild's log stamp, the build's id (20261013.052031).
    pub build: String,
    pub easybuild: String,
    pub homepage: String,
    /// The public page over every build of this version.
    pub records: String,
    pub recipe: RecordFile,
    pub log: RecordFile,
    pub sources: Vec<RecordFile>,
    pub patches: Vec<RecordFile>,
}

/// One file of a build: its name, public URL ("" when withheld) and sha256;
/// `note` says why a source is not mirrored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordFile {
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub note: String,
}

/// One applied patch: its file, whether it is ndexr's own (in the kit) or
/// came with EasyBuild's upstream recipe, why (its own header) and its size.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    pub file: String,
    pub ours: bool,
    pub why: String,
    pub added: u32,
    pub removed: u32,
}

/// A package name as the catalog spells it: lower case, `_` and `.` as `-`
/// (torch, nvidia-cublas, polars-runtime-32).
pub fn pkg_key(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// Where an installed package's machine code came from, read off the site
/// libraries themselves (host.rs `provenance`, /view/provenance.json):
/// compiled here, no machine code at all, or a binary built somewhere else
/// and downloaded - a manylinux wheel from PyPI, an R binary from a package
/// manager (operator, 2026-10-21: "catching and understanding the use of
/// external binaries in a regulatory setting").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    /// The language (R, Python), the package as the catalog names it, how it
    /// came, what says so (a wheel's tag, a DESCRIPTION field), and the sets
    /// it came that way in.
    pub language: String,
    pub name: String,
    pub version: String,
    /// "external" (a binary built elsewhere), "built" (compiled here),
    /// "pure" (no compiled code).
    pub how: String,
    pub evidence: String,
    pub sets: Vec<String>,
    /// For a downloaded binary: the reason the stack kit's
    /// `wheel-exceptions.tsv` gives for taking it ("" = not on that list - a
    /// download nobody accounted for).
    #[serde(default)]
    pub reason: String,
    /// For a downloaded binary: what the next release does about it, from the
    /// stack kit's `binary-plan.tsv` - "source", "remove" or "keep" ("" = no
    /// decision yet) - and the line saying how or why.
    #[serde(default)]
    pub fate: String,
    #[serde(default)]
    pub plan: String,
}

/// What an env set's module loads, read from its easyconfig's
/// `dependencies` (host.rs `env_uses`, /view/envdeps.json): the EasyBuild
/// modules the set is built on, each as EasyBuild names its module version
/// (R 4.6.1-foss-2024a). The catalog itself does not carry these.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvUses {
    /// The set's module: env/R/4.6.1-bioc3.24.
    pub module: String,
    /// The easyconfig it was read from; empty with `error` when none was found.
    pub path: String,
    pub uses: Vec<EnvUse>,
    pub error: String,
}

/// The stack kit's record sets and their combinations (host.rs `env_sets`,
/// /view/envsets.json): every language set the kit defines, whether or not
/// it is built yet, and each env/<combo> as the two sets it joins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvSets {
    pub sets: Vec<KitSet>,
    pub combos: Vec<KitCombo>,
    /// Each installed Julia package's repository, from the General registry
    /// in the set's depot (host.rs `julia_repos`): the catalog carries no
    /// homepage for them, and an owner is read from it (atlas/owners.rs).
    #[serde(default)]
    pub repos: std::collections::HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KitSet {
    /// R/4.6.1-bioc3.24, Julia/1.11.7: the module is env/<set>.
    pub set: String,
    pub language: String,
    pub records: u32,
    /// Its manifest's packages - only for the sets asked for (a set the
    /// catalog does not have yet).
    pub packages: Vec<KitPackage>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KitPackage {
    pub name: String,
    pub version: String,
    pub group: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KitCombo {
    /// r4.6_py3.13-release: the module is env/<name>.
    pub name: String,
    pub sets: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnvUse {
    pub name: String,
    pub version: String,
}

/// Find in files' answer: each matching line, how many files were read,
/// and whether it stopped at the limit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrepView {
    pub root: String,
    pub hits: Vec<GrepHit>,
    pub files: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrepHit {
    pub path: String,
    /// 1-based.
    pub line: usize,
    pub text: String,
}

/// What a file sent in Chat may weigh: a phone's photo or a minute of its
/// video (10 MB until 2026-12-13). Base64 makes it a third larger, inside the
/// server's 40 MB request (server.rs, multiuser.rs BODY_MAX).
pub const DM_FILE_MAX: usize = 25 << 20;

/// Messages, all at once (Query::Inbox).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InboxView {
    pub me: String,
    pub admin: bool,
    /// Others may see me and message me first.
    pub public: bool,
    /// Who can find me: "private", "org" or "public" (InboxAct::Findable).
    pub findable: String,
    /// My email's domain is one an organization owns (not gmail.com and the
    /// like), so "org" means something for me.
    pub has_org: bool,
    /// My email's organization ("regeneron.com"), "" when it has none: what
    /// the "org" audience names.
    #[serde(default)]
    pub org: String,
    /// My four privacy answers (AGENTS-shared.md 7c): find_by, online_to,
    /// message_by, projects_to -> only_me | connections | org | everyone.
    /// Missing ones are the database's defaults.
    #[serde(default)]
    pub privacy: std::collections::BTreeMap<String, String>,
    pub requests: Vec<RequestView>,
    pub people: Vec<Person>,
    /// Public people whose username holds what is typed in Chat's "with",
    /// here now or not (operator, 2026-10-18: "if a user has allowed themselves
    /// to be public ... they're searchable through chat").
    pub found: Vec<Person>,
    /// The chat with the person asked for, oldest first.
    pub chat: Vec<DmView>,
    /// For an admin: requests open or being worked on, everyone's.
    pub open: i64,
    /// Who I am connected with, and who asked to be.
    pub connections: Vec<Connection>,
    /// Groups I am in or invited to.
    pub groups: Vec<GroupView>,
    /// Domains shared with me, and the ones I shared.
    pub shares: Vec<ShareView>,
}

/// A connection (src/sql/tables/people_sharing.sql): two people who may
/// message, invite and share with each other once one accepted the other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub username: String,
    /// "pending" or "accepted".
    pub status: String,
    /// They asked me: mine to accept.
    pub incoming: bool,
    pub live: bool,
}

/// A group people made, as one of its members (or an invitee) sees it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupView {
    pub id: i64,
    pub name: String,
    /// I made it.
    pub mine: bool,
    /// I accepted my place; false while I am only invited.
    pub member: bool,
    pub members: Vec<String>,
    pub invited: Vec<String>,
    /// The last message in its chat, and when.
    pub last: String,
    pub last_at: String,
}

/// A domain shared: with me, or by me.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShareView {
    pub id: i64,
    pub domain: String,
    /// "use" (open it through its gate) or "edit" (work on it too).
    pub role: String,
    /// "offered", "accepted" or "declined".
    pub status: String,
    /// Its owner's username.
    pub owner: String,
    /// I own it.
    pub mine: bool,
    /// The person (username) or group (name) it is shared with.
    pub to: String,
    /// The group it is shared with; 0 = a person.
    pub group: i64,
    pub at: String,
}

impl InboxView {
    #[cfg(test)]
    /// What the toolbar's Messages badge counts.
    pub fn unread(&self) -> i64 {
        self.requests_new() + self.chat_new()
    }

    /// New on the Requests tab: answers to mine not read yet, and (an admin)
    /// others' requests waiting on the team.
    pub fn requests_new(&self) -> i64 {
        self.requests.iter().filter(|r| r.unread).count() as i64
    }

    /// New on the Chat tab: messages, and asks to connect, join or share.
    /// The two tabs' counts add up to the badge, so it never counts what
    /// neither tab shows (operator, 2026-11-30: "says 10 messages, see none").
    pub fn chat_new(&self) -> i64 {
        self.people.iter().map(|p| p.unread).sum::<i64>()
            + self.connections.iter().filter(|c| c.incoming).count() as i64
            + self.groups.iter().filter(|g| !g.member).count() as i64
            + self.shares.iter().filter(|s| !s.mine && s.status == "offered").count() as i64
    }
}

/// What a request may carry: a few screenshots, a recording, a document.
pub const REQUEST_FILES_MAX: usize = 24 << 20;

/// `trying` with the system information after it, when the person allowed
/// it (operator, 2026-11-14: "a box which allows to send system information
/// ... must be granted permission ... defaults to no"). Cut to the 4000
/// characters a request's field holds, the person's own words first.
pub fn with_system(trying: &str, system: &str) -> String {
    const ROOM: usize = 4000;
    let system = system.trim();
    if system.is_empty() {
        return trying.chars().take(ROOM).collect();
    }
    let words: String = trying.chars().take(ROOM / 2).collect();
    let head = "System information (sent with the person's permission):\n";
    let left = ROOM.saturating_sub(words.chars().count() + head.len() + 2);
    let sys: String = system.chars().take(left).collect();
    if words.trim().is_empty() { format!("{head}{sys}") } else { format!("{words}\n\n{head}{sys}") }
}

/// A file sent with a request: its name and its bytes as a data URL
/// (`data:image/png;base64,…`) or bare base64.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub data: String,
}

impl Attachment {
    /// The bytes, whichever way they were written.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn bytes(&self) -> Option<Vec<u8>> {
        b64_decode(self.data.split_once(";base64,").map_or(self.data.as_str(), |(_, b)| b))
    }

    /// About how many bytes it carries (base64 is 4 characters for 3).
    pub fn size(&self) -> usize {
        self.data.split_once(',').map_or(self.data.len(), |(_, b)| b.len()) / 4 * 3
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Plots cross the wire as base64 (JSON has no bytes).
// Also the web's dropped files for Send a request (app.rs).
pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let v = B64.iter().position(|&b| b == ch)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {

    /// The badge is the two tabs' counts added: "10 new" with nothing to
    /// see in either tab was the operator's 2026-11-30 screenshot.
    #[test]
    fn the_badge_is_what_the_tabs_show() {
        let req = |mine: bool, unread: bool| RequestView { mine, unread, status: "resolved".into(), ..Default::default() };
        let v = InboxView {
            requests: vec![req(true, true), req(true, false), req(false, true)],
            people: vec![Person { unread: 3, ..Default::default() }],
            groups: vec![GroupView { member: false, ..Default::default() }, GroupView { member: true, ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(v.requests_new(), 2);
        assert_eq!(v.chat_new(), 4);
        assert_eq!(v.unread(), 6);
    }
    #[test]
    fn a_failed_preflight_names_the_failed_item() {
        let out: Vec<String> = ["  \u{2714} arch          x86_64", "  ✘ fuse          /dev/fuse missing — the mount cannot work here", "                → containers need --device /dev/fuse", "", "Error: preflight failed — fix the ✘ items above"].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::JobView { lines: out, ..Default::default() }.why(), "fuse /dev/fuse missing — the mount cannot work here → containers need --device /dev/fuse");
        assert_eq!(super::JobView { lines: vec!["one".into(), "two".into(), "".into()], ..Default::default() }.why(), "two");
        // A fresh Gentoo: the stage's own ERROR line, not the logout's TERM complaint.
        let gentoo: Vec<String> = ["$ ndexr install cvmfs --yes", "[ndexr] CVMFS: stack.ndexr.io at /opt/ndexr/stack", "[ndexr] ERROR: no apt-get and no dnf/microdnf — cannot install the CVMFS client", "--- why /opt/ndexr/stack has no use.sh", "  not mounted", "TERM environment variable not set."].iter().map(|s| s.to_string()).collect();
        assert_eq!(super::JobView { lines: gentoo, ..Default::default() }.why(), "[ndexr] ERROR: no apt-get and no dnf/microdnf — cannot install the CVMFS client");
        // Report #196: no marked line, so the CLI's own last word - not the
        // CernVM-FS journal noise the diagnostics end on.
        let dns: Vec<String> = ["$ ndexr install cvmfs --yes", "curl: (6) Could not resolve host: repo.ndexr.io", "could not download https://repo.ndexr.io/ndexr/install/cvmfs.sh.sha256 to check the configurator - this computer's DNS or network failed; Set up again tries once more", "--- why /opt/ndexr/stack has no use.sh", "  not mounted", "Nov 19 22:49:54 h cvmfs2[36519]: configuration repository directory does not exist: /cvmfs/cvmfs-config.cern.ch/etc/cvmfs/config.d"].iter().map(|s| s.to_string()).collect();
        assert!(super::JobView { lines: dns, ..Default::default() }.why().starts_with("could not download https://repo.ndexr.io"));
    }


    #[test]
    fn a_posit_mark_is_found_as_the_gate_finds_it() {
        assert_eq!(super::posit_mark("shiny-2028.ndexr.io"), Some("shiny"));
        assert_eq!(super::posit_mark("My-RStudio.ndexr.io"), Some("rstudio"));
        assert_eq!(super::posit_mark("positron.ndexr.io"), Some("positron"));
        assert_eq!(super::posit_mark("inlet.ndexr.io"), None);
        assert_eq!(super::posit_mark_words("shiny-2028.ndexr.io", "shiny"), "\"shiny\" is Posit's trademark and cannot be in an ndexr address - try lessons-2028.ndexr.io");
    }

    #[test]
    fn a_start_says_where_it_has_got_to() {
        use super::{start_phase, BoxView, JobView};
        let job = |lines: &[&str], running: bool, ok: Option<bool>| JobView { what: "four-box-gpu: kick off".into(), running, ok, lines: lines.iter().map(|l| l.to_string()).collect(), ..Default::default() };
        assert_eq!(start_phase(&job(&[], true, None), None), ("Asking AWS to start the machine".into(), false, false));
        assert!(start_phase(&job(&["started i-0abc at 54.12.3.4"], true, None), None).0.contains("54.12.3.4"));
        assert_eq!(start_phase(&job(&["54.12.3.4", "ndexr update"], true, None), None).0, "Updating ndexr on the machine");
        assert_eq!(start_phase(&job(&["[ndexr up] stack up"], true, None), None).0, "The build has begun on the machine");
        let running = BoxView { state: "running".into(), step: "R".into(), step_index: 3, steps: 9, ..Default::default() };
        assert_eq!(start_phase(&job(&["[ndexr up]"], false, Some(true)), Some(&running)), ("Building · step 3 of 9, R".into(), true, false));
        let (t, done, failed) = start_phase(&job(&["no capacity"], false, Some(false)), None);
        assert!(t.ends_with("no capacity") && done && failed);
        let shut = JobView { what: "four-box-gpu: shut down".into(), running: true, ..Default::default() };
        assert_eq!(start_phase(&shut, Some(&running)).0, "Shutting the machine down");
    }

    #[test]
    fn local_urls_are_found_where_servers_print_them() {
        use super::{local_url, port_address};
        assert_eq!(local_url("Listening on http://127.0.0.1:4321").as_deref(), Some("http://127.0.0.1:4321/"));
        assert_eq!(local_url("Browse at http://localhost:4200/docs/index.html\x1b[0m").as_deref(), Some("http://127.0.0.1:4200/docs/index.html"));
        assert_eq!(local_url("Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...").as_deref(), Some("http://127.0.0.1:8000/"));
        assert_eq!(local_url("see https://ndexr.io and http://example.com:80/"), None);
        assert_eq!(port_address("http://127.0.0.1:4200/a/b.html").as_deref(), Some("/port/4200/a/b.html"));
        assert!(super::renders("/x/_quarto.yml") && super::renders("a.md") && super::renders("n.ipynb") && !super::renders("a.R"));
    }

    use super::*;

    #[test]
    fn base64_round_trips() {
        for s in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            let e = b64_encode(s.as_bytes());
            assert_eq!(b64_decode(&e).unwrap(), s.as_bytes());
        }
        assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
    }

    #[test]
    fn languages_come_from_file_names() {
        assert_eq!(Lang::of_path("analysis.R"), Some(Lang::R));
        assert_eq!(Lang::of_path("report.Rmd"), Some(Lang::R));
        assert_eq!(Lang::of_path("/x/y/model.py"), Some(Lang::Python));
        assert_eq!(Lang::of_path("README.md"), None);
        assert_eq!(Lang::of_path("Makefile"), None);
    }

    #[test]
    fn a_language_outside_the_four_is_refused_at_the_boundary() {
        assert!(serde_json::from_str::<Query>(r#"{"q":"eval","lang":"bash","code":"id"}"#).is_err());
        assert!(serde_json::from_str::<Query>(r#"{"q":"eval","lang":"julia","code":"1+1"}"#).is_ok());
        assert!(serde_json::from_str::<Query>(r#"{"q":"eval","lang":"fortran","code":"x"}"#).is_err());
        assert!(serde_json::from_str::<Query>(r#"{"q":"eval","lang":"python","code":"1+1"}"#).is_ok());
        assert!(serde_json::from_str::<Query>(r#"{"q":"eval","lang":"shell","code":"ml av"}"#).is_ok());
    }

    #[test]
    fn per_language_settings_become_one_module() {
        let old: Settings = serde_json::from_str(r#"{"project_dir":"","r_module":"env/r4.1_py3.11-release","py_module":"env/r4.6_py3.13-release"}"#).unwrap();
        let s = old.one_module();
        assert_eq!(s.module, "env/r4.1_py3.11-release");
        assert_eq!(s.module(Lang::Python), s.module(Lang::Shell));
        let saved = serde_json::to_string(&s).unwrap();
        assert!(saved.contains("\"module\"") && !saved.contains("r_module"), "{saved}");
        let new: Settings = serde_json::from_str(r#"{"module":"R/4.6.1-foss-2024a","r_module":"env/x"}"#).unwrap();
        assert_eq!(new.one_module().module, "R/4.6.1-foss-2024a", "a saved module wins over leftovers");
    }

    #[test]
    fn documents_and_engines() {
        assert!(is_document("/x/report.qmd") && is_document("a.Rmd") && !is_document("a.R"));
        assert_eq!(Lang::of_engine("python"), Some(Lang::Python));
        assert_eq!(Lang::of_engine("R"), Some(Lang::R));
        assert_eq!(Lang::of_engine("bash"), Some(Lang::Shell));
        assert_eq!(Lang::of_engine("julia"), Some(Lang::Julia));
        assert_eq!(Lang::of_path("fit.jl"), Some(Lang::Julia));
        assert_eq!(Lang::of_path("run.sh"), Some(Lang::Shell));
    }

    #[test]
    fn cvmfs_settings_are_checked_before_they_reach_a_root_file() {
        let ok = CvmfsSettings { proxy: "http://squid.site:3128|http://s2:3128;DIRECT".into(), cache_base: "/scratch/cvmfs".into(), quota_mb: "20000".into() };
        assert!(ok.check().is_ok());
        assert!(CvmfsSettings::default().check().is_ok());
        for bad in [
            CvmfsSettings { proxy: "DIRECT\nCVMFS_SERVER_URL=http://evil".into(), ..Default::default() },
            CvmfsSettings { proxy: "$(id)".into(), ..Default::default() },
            CvmfsSettings { cache_base: "relative/cache".into(), ..Default::default() },
            CvmfsSettings { cache_base: "/a/../etc".into(), ..Default::default() },
            CvmfsSettings { quota_mb: "10".into(), ..Default::default() },
            CvmfsSettings { quota_mb: "lots".into(), ..Default::default() },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }
}

/// What the Files tab shows in place rather than as text (operator,
/// 2026-10-14: "images, pdfs, etc when clicked render in place"), by
/// extension, with the type it is served as.
pub fn preview_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "m4a" => "audio/mp4",
        _ => return None,
    })
}

/// Where the person stands with Claude - credentials.ndexr.io/connect.r's
/// `summary`: claude_access's verdict and words, their own credential if one
/// is connected, and the shared seat's weekly allowance (what someone with no
/// Claude of their own runs the sub-* models on).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClaudeView {
    /// "operator" | "own" | "plan" | "none" | "unknown"
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub detail: String,
    /// e.g. "Your Claude · subscription", "House Claude".
    #[serde(default)]
    pub label: String,
    /// "oauth_token" | "api_key" when their own is connected.
    #[serde(default)]
    pub cred_kind: Option<String>,
    #[serde(default)]
    pub last4: Option<String>,
    #[serde(default)]
    pub seat_left: Option<i64>,
    #[serde(default)]
    pub seat_limit: Option<i64>,
    #[serde(default)]
    pub seat_allowed: Option<bool>,
    #[serde(default)]
    pub seat_message: Option<String>,
    #[serde(default)]
    pub seat_resets: Option<String>,
}

/// Agent mode in a console (`Query::Assist`) found no OpenAI key: the console
/// answers with the ways forward (Connect OpenAI, the domain's agent, run as
/// typed) instead of the error alone.
pub const NO_OPENAI: &str = "no OpenAI key is connected";

impl ClaudeView {
    /// Their own Claude is connected.
    pub fn own(&self) -> bool {
        self.kind == "own"
    }
}

/// One account as api.ndexr.io/account.r's `overview` has it - the Account tab.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountView {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub personal_domain: Option<String>,
    #[serde(default)]
    pub provision_status: Option<String>,
    #[serde(default)]
    pub is_admin: bool,
    /// https://code.<personal domain>, when the account has a username.
    #[serde(default)]
    pub cell: Option<String>,
    #[serde(default)]
    pub cell_enabled: bool,
    #[serde(default)]
    pub cell_last_seen: Option<String>,
    #[serde(default)]
    pub idle_timeout_min: Option<i64>,
    /// The account's sites stay up with no visitors: it pays (billing's
    /// tier), or its timeout is 0. Else they rest after idle_timeout_min and
    /// wake on the next visit (api.ndexr.io account.r, 2026-11-17).
    #[serde(default)]
    pub always_awake: bool,
    /// A username, uid, ports and personal domain exist.
    #[serde(default)]
    pub ready: bool,
    /// The cell's app and code ports listening; None = could not be asked.
    #[serde(default)]
    pub up_app: Option<bool>,
    #[serde(default)]
    pub up_code: Option<bool>,
    #[serde(default)]
    pub domains: Vec<AccountDomain>,
    #[serde(default)]
    pub keys: Vec<AccountKey>,
    #[serde(default)]
    pub events: Vec<AccountEvent>,
    #[serde(default)]
    pub claude: Option<ClaudeView>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountDomain {
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub access_level: String,
    #[serde(default)]
    pub published: bool,
    /// What serves it now (accounts.r served_by): "cell", "platform", …
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountKey {
    #[serde(default)]
    pub key_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub scopes: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub last_used_at: Option<String>,
    #[serde(default)]
    pub use_count: i64,
    #[serde(default)]
    pub revoked_at: Option<String>,
    /// The key this app is signed in with (desktop only).
    #[serde(default)]
    pub this: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountEvent {
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default)]
    pub audience: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
}

/// What `Query::Assist` wrote: code for the input, nothing else.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AssistReply {
    pub code: String,
    #[serde(default)]
    pub model: String,
}

/// Query::ProjectNames' answer.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectNames {
    /// Shared with me and waiting for me to take it.
    pub offered: Vec<OfferedShare>,
    /// Of the names asked about, the ones someone else holds.
    pub taken: Vec<TakenName>,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfferedShare {
    pub id: i64,
    pub domain: String,
    /// Who shared it, as others see them.
    pub owner: String,
    pub role: String,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TakenName {
    pub host: String,
    pub owner: String,
}

#[cfg(test)]
mod with_system_tests {
    use super::with_system;

    #[test]
    fn system_information_goes_only_when_given_and_fits_the_field() {
        assert_eq!(with_system("I was building", ""), "I was building", "not allowed: nothing added");
        let t = with_system("I was building", "Cove: v1 · linux");
        assert!(t.starts_with("I was building\n\nSystem information (sent with the person's permission):\nCove: v1"), "{t}");
        assert!(with_system("", "Cove: v1").starts_with("System information"));
        let long = with_system(&"w".repeat(5000), &"s".repeat(5000));
        assert!(long.chars().count() <= 4000 && long.contains("System information"), "{}", long.chars().count());
    }
}

/// A software stack Cove can take its modules from (host/stacks.rs, and
/// templates/starters/_cove/stack.sh for projects' shells): the ndexr stack,
/// EESSI or Compute Canada's - one model, Lmod over a read-only CernVM-FS
/// repository, entered differently and spelling programs differently.
pub struct StackProfile {
    /// The word saved (`stack_source`) and read by stack.sh.
    pub key: &'static str,
    pub name: &'static str,
    /// What a shell sources to get `ml` and the stack's modules.
    pub init: &'static str,
    /// Run after `init`: Compute Canada's modules appear under a standard
    /// environment that its login profile does not load by itself.
    pub after: &'static str,
    /// Where to read about it and mount it.
    pub site: &'static str,
}

pub const STACKS: [StackProfile; 3] = [
    StackProfile { key: "ndexr", name: "ndexr stack", init: "/opt/ndexr/stack/use.sh", after: "", site: "https://stack.ndexr.io/" },
    StackProfile {
        key: "eessi",
        name: "EESSI",
        init: "/cvmfs/software.eessi.io/versions/2023.06/init/bash",
        after: "",
        site: "https://www.eessi.io/docs/getting_access/native_installation/",
    },
    StackProfile {
        key: "computecanada",
        name: "Compute Canada",
        init: "/cvmfs/soft.computecanada.ca/config/profile/bash.sh",
        after: "module load StdEnv/2023",
        site: "https://docs.alliancecan.ca/wiki/Accessing_CVMFS",
    },
];

/// How Cove signs in to the person's own AWS (host/secrets.rs). Names, URLs
/// and ids only: nothing here is a secret, and the keys a sign-in gives are
/// short-lived and kept in memory.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "via", rename_all = "snake_case")]
pub enum AwsLogin {
    #[default]
    None,
    /// Okta in front of AWS IAM Identity Center: the AWS access portal
    /// (https://<name>.awsapps.com/start) sends the sign-in to Okta.
    IdentityCenter { start_url: String, sso_region: String, account_id: String, role: String },
    /// Okta directly: an Okta OIDC app with the device grant, and an IAM role
    /// that trusts Okta as a web identity provider.
    Okta { domain: String, client_id: String, auth_server: String, role_arn: String },
    /// A profile already in ~/.aws/config (SSO, credential_process, keys).
    Profile { name: String },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AwsSetup {
    #[serde(default)]
    pub login: AwsLogin,
    /// Where Secrets Manager and Bedrock are asked; "" = us-east-1.
    #[serde(default)]
    pub region: String,
    /// Secrets are named <prefix><kind>; "" = "cove/".
    #[serde(default)]
    pub prefix: String,
    /// Claude runs on Amazon Bedrock with these keys, as this model id; "" = not.
    #[serde(default)]
    pub bedrock_model: String,
    /// Agent runs get the AWS keys too (terminals always do).
    #[serde(default)]
    pub agents_use_aws: bool,
}

/// A sign-in waiting for the person: open `url`, check `code` matches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceCode {
    pub url: String,
    pub code: String,
}

/// One key Cove keeps in Secrets Manager.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecretRow {
    /// "claude" | "openai" | "posit" (Posit Connect Cloud).
    pub kind: String,
    /// Its name in Secrets Manager.
    pub name: String,
    pub stored: bool,
    /// "sk-ant-o…abcd" when stored.
    #[serde(default)]
    pub masked: String,
    /// The same kind of key is also kept in a file on this computer.
    #[serde(default)]
    pub on_disk: bool,
}

/// Where the person's AWS sign-in and kept keys stand (Query::Aws*).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AwsView {
    /// `aws --version`, "" when the AWS CLI is not here.
    #[serde(default)]
    pub cli: String,
    #[serde(default)]
    pub setup: AwsSetup,
    /// Profiles in ~/.aws/config.
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default)]
    pub signed_in: bool,
    /// The ARN the keys act as.
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub account: String,
    /// Seconds until the keys expire; renewed before then while the sign-in lasts.
    #[serde(default)]
    pub expires_in: u64,
    #[serde(default)]
    pub pending: Option<DeviceCode>,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub secrets: Vec<SecretRow>,
    /// What the last action did, in words.
    #[serde(default)]
    pub note: String,
}

/// A project as Posit Connect Cloud would take it (Query::PositStatus).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PositView {
    /// What it is to Posit: "shiny", "rmarkdown", "quarto", "streamlit",
    /// "dash", "shiny-python", "notebook", "html"; "" when it cannot go.
    #[serde(default)]
    pub kind: String,
    /// The same in words: "R · Shiny".
    #[serde(default)]
    pub label: String,
    /// Why it cannot be published, when kind is "".
    #[serde(default)]
    pub why_not: String,
    /// The Connect Cloud account kept for this person, "" when none.
    #[serde(default)]
    pub account: String,
    /// The project's files, relative, and whether a publish sends each by default.
    #[serde(default)]
    pub files: Vec<(String, bool)>,
    /// Where it was published before, from rsconnect's own records in the project.
    #[serde(default)]
    pub before: Vec<PositDeployment>,
}

/// One earlier publish: rsconnect/…/*.dcf or rsconnect-python/*.json.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PositDeployment {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub account: String,
}

/// The deployment's model server and what it lists (Query::LocalModels).
/// Empty `url`: no model server is set here, and the picker shows none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalModelsView {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub models: Vec<String>,
    /// Why the list is empty when the server did not answer.
    #[serde(default)]
    pub error: Option<String>,
    /// The server is switched off for a while, and why in its own words: the
    /// models are listed and none can be used.
    #[serde(default)]
    pub paused: Option<String>,
}

/// What a person reads when they ask a paused model server for a turn.
pub fn models_disabled(why: &str) -> String {
    format!("ndexr's own models are disabled: {why}. Pick a Claude or ChatGPT model in the model menu, or send this again later")
}

/// Model ids as each provider lists them (Query::OfferedModels, BedrockModels);
/// project/models.rs names and orders them. Empty: not read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfferedModels {
    pub anthropic: Vec<String>,
    pub openai: Vec<String>,
    pub bedrock: Vec<String>,
}

/// Where the person's OpenAI stands for the agent (Query::OpenAiStatus).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OpenAiView {
    /// The Codex CLI is installed for this account.
    #[serde(default)]
    pub installed: bool,
    /// It can answer: a key kept here or in the environment, or Codex's own sign-in.
    #[serde(default)]
    pub ready: bool,
    /// How it is signed in: "API key …abcd", "Codex sign-in", "" when not.
    #[serde(default)]
    pub how: String,
    /// What to do next, when not ready.
    #[serde(default)]
    pub detail: String,
}

#[cfg(test)]
mod progress_tests {
    use super::ProjProgress;

    #[test]
    fn a_status_json_reads_as_progress_and_others_do_not() {
        let v = serde_json::json!({
            "schema": "riemann.status/1", "objective": "Teach the proof.",
            "progress": {"percent": 73.6, "done": 25, "items": 29, "by_stream": [{"stream": "discovery", "percent": 100, "done": 5, "items": 5}]},
            "blockers": [{"title": "Endgame", "reason": "Needs Lean"}],
            "forecast": {"assumes": "blockers clear", "estimate": {"earliest": "2026-12-19", "latest": "2027-01-29"}},
            "verification": {"formal": [{"title": "Certified", "state": "verified externally"}]}
        });
        let p = ProjProgress::from_json(&v).expect("progress");
        assert_eq!((p.done, p.items, p.streams.len(), p.blockers.len(), p.checks.len()), (25, 29, 1, 1, 1));
        assert_eq!((p.earliest.as_str(), p.latest.as_str()), ("2026-12-19", "2027-01-29"));
        assert!(ProjProgress::from_json(&serde_json::json!({"status": "ok"})).is_none());
    }
}
