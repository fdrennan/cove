//! Jobs on a Slurm cluster, from a project (docs/posit-brief.md §4, item 1:
//! Workbench sells its Slurm launcher as a paid tier; Cove's is part of Cove).
//!
//! A job is a script run by `sbatch` as the person, in the project's folder,
//! with the project's stack loaded the way its app loads it
//! (`.cove/<language>/env.sh`). Everything about a job is a file under the
//! project's `.cove/run/jobs/` (git ignores `.cove/run/`):
//!
//!   <id>.json   what was asked (`JobRecord`)
//!   <id>.sh     the batch script that ran
//!   <id>.log    its output, stdout and stderr together
//!   <id>.exit   its exit code, written by the script as it ends
//!   <id>.state  the end Slurm reported, when it ended without writing .exit
//!               (cancelled, out of time, out of memory)
//!
//! The files are the record because this cluster keeps none: there is no
//! slurmdbd (job_submit.lua says why), so `sacct` has nothing and a job
//! leaves `scontrol` 300 s (MinJobAge) after it ends.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::api::{JobRecord, JobSpec, Partition, Slurm, SlurmJob, Submitted};

const DIR: &str = ".cove/run/jobs";

/// The stack module a language's job loads when the project has no env.sh
/// of that language (a Node project running an R script): the ndexr stack's
/// names, which stack_ml maps onto EESSI's or Compute Canada's.
fn default_modules(lang: &str) -> &'static str {
    match lang {
        "r" => "env/r4.6_py3.13-release R",
        "python" => "env/Python/3.13.15 env/r4.6_py3.13-release Python",
        "julia" => "Julia",
        _ => "",
    }
}

/// What this machine's Slurm offers, and this project's jobs, newest first.
pub fn view(dir: &str) -> Result<Slurm, String> {
    let root = super::resolve(dir)?;
    let Some(partitions) = partitions() else {
        return Ok(Slurm { here: false, why: "This machine has no Slurm cluster: sinfo is not installed or no controller answers.".into(), ..Default::default() });
    };
    let live = queue();
    let mut jobs = Vec::new();
    for rec in records(&root) {
        jobs.push(job_of(&root, rec, &live));
    }
    jobs.sort_by(|a, b| b.rec.submitted.cmp(&a.rec.submitted));
    Ok(Slurm { here: true, why: String::new(), partitions, jobs })
}

/// Submit `spec` from the project at `dir`. The note is what Slurm said on
/// stderr: job_submit.lua clamps an oversize request and says so there.
pub fn submit(dir: &str, spec: &JobSpec) -> Result<Submitted, String> {
    let root = super::resolve(dir)?;
    let command = spec.command.trim();
    if command.is_empty() {
        return Err("Give the job a command to run.".into());
    }
    let jobs = root.join(DIR);
    std::fs::create_dir_all(&jobs).map_err(|e| format!("{}: {e}", jobs.display()))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let tmp = jobs.join(format!("new-{}-{stamp}.sh", std::process::id()));
    std::fs::write(&tmp, script(&root, spec)).map_err(|e| format!("{}: {e}", tmp.display()))?;
    // sbatch hands the job its own environment (--export=ALL), so it gets a
    // clean one: a Cove server's variables (its token, its session's paths)
    // are not the job's business. The stack comes from env.sh, not from here.
    let mut cmd = Command::new("sbatch");
    cmd.env_clear().arg("--parsable").arg(&tmp).current_dir(&root);
    cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin").env("HOME", super::home());
    for k in ["USER", "LOGNAME", "LANG", "TZ"] {
        if let Ok(v) = std::env::var(k) {
            cmd.env(k, v);
        }
    }
    let out = cmd.output();
    let out = match out {
        Ok(o) => o,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("sbatch: {e}"));
        }
    };
    let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(if said.is_empty() { format!("sbatch failed ({})", out.status) } else { said });
    }
    // --parsable: "<id>" or "<id>;<cluster>".
    let id = String::from_utf8_lossy(&out.stdout).trim().split(';').next().unwrap_or_default().to_owned();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("sbatch answered {:?}, not a job id", String::from_utf8_lossy(&out.stdout)));
    }
    let _ = std::fs::rename(&tmp, jobs.join(format!("{id}.sh")));
    // What the cluster granted, which a submit policy may have cut without a
    // word on stderr (2026-12-04: freddy-test asked for 8 CPUs, the job ran on
    // 4, and sbatch said nothing). The record keeps what was granted.
    let mut spec = spec.clone();
    let mut said = said;
    if let Some(got) = granted_cpus(&id) {
        if got != spec.cpus.max(1) {
            let cut = format!("Slurm gave this job {got} CPUs, not the {} asked: the cluster limits each job.", spec.cpus);
            said = if said.is_empty() { cut } else { format!("{said} {cut}") };
            spec.cpus = got;
        }
    }
    let rec = JobRecord { id: id.clone(), spec, submitted: stamp, commit: commit_of(&root) };
    let json = serde_json::to_string_pretty(&rec).map_err(|e| e.to_string())?;
    std::fs::write(jobs.join(format!("{id}.json")), json).map_err(|e| e.to_string())?;
    Ok(Submitted { id, note: said })
}

/// The CPUs a job's script gets, from `scontrol`: CPUs/Task, what the job
/// sees as SLURM_CPUS_PER_TASK. Not NumCPUs: job 99 asked 8, was cut to 4
/// per task, and still showed NumCPUs=8 (whole cores, two threads each).
fn granted_cpus(id: &str) -> Option<u32> {
    let o = Command::new("scontrol").args(["show", "job", "-o", id]).output().ok().filter(|o| o.status.success())?;
    String::from_utf8_lossy(&o.stdout).split_whitespace().find_map(|w| w.strip_prefix("CPUs/Task=")).and_then(|n| n.parse().ok())
}

/// Cancel a job of this project's. `scancel` refuses anyone else's job.
pub fn cancel(dir: &str, id: &str) -> Result<(), String> {
    let root = super::resolve(dir)?;
    if !id.chars().all(|c| c.is_ascii_digit()) || !root.join(DIR).join(format!("{id}.json")).is_file() {
        return Err(format!("{id} is not a job of this project's"));
    }
    let out = Command::new("scancel").arg(id).output().map_err(|e| format!("scancel: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let _ = std::fs::write(root.join(DIR).join(format!("{id}.state")), "CANCELLED");
    Ok(())
}

/// The end of a job's output.
pub fn log(dir: &str, id: &str) -> Result<crate::api::FileText, String> {
    let root = super::resolve(dir)?;
    if !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("{id}: not a job id"));
    }
    let p = root.join(DIR).join(format!("{id}.log"));
    if !p.is_file() {
        return Ok(crate::api::FileText { path: String::new(), text: String::new() });
    }
    let text = super::tail_text(&p, 64 * 1024)?;
    Ok(crate::api::FileText { path: p.display().to_string(), text })
}

/// The batch script: Slurm's options, the project's stack, the command, and
/// its exit code written where Cove reads it. The command is the person's
/// own and runs as them, so it goes in as written.
fn script(root: &Path, spec: &JobSpec) -> String {
    let one_line = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
    let name = match one_line(&spec.name).trim() {
        "" => "cove-job".to_owned(),
        n => n.to_owned(),
    };
    let dir = root.join(DIR);
    let mut s = String::from("#!/usr/bin/env bash\n");
    s += &format!("#SBATCH --job-name={}\n", name.replace(' ', "_"));
    s += &format!("#SBATCH --chdir={}\n", root.display());
    s += &format!("#SBATCH --output={}/%j.log\n", dir.display());
    if !spec.partition.trim().is_empty() {
        s += &format!("#SBATCH --partition={}\n", one_line(spec.partition.trim()));
    }
    s += &format!("#SBATCH --cpus-per-task={}\n", spec.cpus.max(1));
    if spec.mem_gb > 0 {
        s += &format!("#SBATCH --mem={}G\n", spec.mem_gb);
    }
    if spec.minutes > 0 {
        s += &format!("#SBATCH --time={}\n", spec.minutes);
    }
    if spec.gpus > 0 {
        s += &format!("#SBATCH --gres=gpu:{}\n", spec.gpus);
    }
    s += &format!(
        r#"
jobs={dir}
{SAY}
say "job $SLURM_JOB_ID on $(hostname) · ${{SLURM_CPUS_PER_TASK:-1}} CPUs · partition $SLURM_JOB_PARTITION"
exit_file="$jobs/$SLURM_JOB_ID.exit"
{load}
set +eu
(
{command}
)
code=$?
say "exited $code"
echo "$code" >"$jobs/$SLURM_JOB_ID.exit"
exit "$code"
"#,
        dir = sh_quote(&dir.display().to_string()),
        load = load_stack(&spec.modules, &spec.lang),
        command = spec.command.trim(),
    );
    s
}

const SAY: &str = r#"say() { printf '── %s %s\n' "$(date -u +%H:%M:%S)" "$*"; }"#;

/// The part of a script that loads the stack (a job's, and a schedule's).
/// Picked modules win, each loaded in turn; one that does not load ends the
/// script before the command runs, 127 in `$exit_file`. Without them (older
/// Cove, older records) the project's stack, as its app gets it: env.sh of
/// this language, else the stack's default module for it.
pub(super) fn load_stack(picked: &str, lang: &str) -> String {
    let mods = modules(picked);
    let lang = match lang {
        l @ ("r" | "python" | "julia") if mods.is_empty() => l,
        _ => "",
    };
    format!(
        r#"{SAY}
mods="{picked}"
lang={lang}
fail() {{ say "$*"; echo 127 >"$exit_file"; exit 127; }}
if [ -n "$mods" ]; then
  if [ -r .cove/stack.sh ]; then
    [ -r .cove/app.env ] && . .cove/app.env
    . .cove/stack.sh
    set +u; stack_enter
  elif [ -r /opt/ndexr/stack/use.sh ]; then
    set +u; . /opt/ndexr/stack/use.sh >/dev/null 2>&1
  fi
  command -v ml >/dev/null 2>&1 || fail "env: no module stack on $(hostname), so $mods cannot load"
  for m in $mods; do
    ml "$m" >/dev/null 2>&1 || fail "env: $m did not load on $(hostname) - ml spider ${{m%%/*}}"
  done
  say "modules: $mods"
elif [ -n "$lang" ] && [ -r ".cove/$lang/env.sh" ]; then
  . ".cove/$lang/env.sh" || fail "env: .cove/$lang/env.sh failed"
elif [ -n "$lang" ] && [ -r .cove/stack.sh ]; then
  [ -r .cove/app.env ] && . .cove/app.env
  . .cove/stack.sh
  if stack_here; then set +u; stack_enter; stack_ml {default}; fi
fi"#,
        picked = mods.join(" "),
        default = default_modules(lang),
    )
}

/// The module names in `list`, each a word Lmod can take (`R/4.6.1-foss-2024a`,
/// `env/r4.6_py3.13-release`); anything else is dropped, so a name can never
/// be shell or an option of ml's.
fn modules(list: &str) -> Vec<&str> {
    list.split_whitespace().filter(|m| m.starts_with(|c: char| c.is_ascii_alphanumeric()) && m.chars().all(|c| c.is_ascii_alphanumeric() || "._/+-".contains(c))).collect()
}

/// The project's commit, "+dirty" when its files differ from it; empty when
/// it is not a git repository or has no commit yet.
pub(super) fn commit_of(root: &Path) -> String {
    let git = |args: &[&str]| Command::new("git").arg("-C").arg(root).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let Some(head) = git(&["rev-parse", "--short=12", "HEAD"]).filter(|h| !h.is_empty()) else { return String::new() };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    if dirty { format!("{head}+dirty") } else { head }
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Every job this project submitted, from its records.
fn records(root: &Path) -> Vec<JobRecord> {
    let Ok(rd) = std::fs::read_dir(root.join(DIR)) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect()
}

/// One row of `squeue`: what the controller says of a job still queued or running.
#[derive(Clone, Debug, Default, PartialEq)]
struct Live {
    state: String,
    reason: String,
    elapsed: String,
    limit: String,
    nodes: String,
}

fn queue() -> std::collections::HashMap<String, Live> {
    let out = Command::new("squeue").args(["--me", "-h", "-o", "%i|%T|%r|%M|%l|%N"]).output();
    let text = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    parse_queue(&text)
}

fn parse_queue(text: &str) -> std::collections::HashMap<String, Live> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').collect();
            (f.len() == 6).then(|| {
                let reason = if f[2] == "None" { String::new() } else { f[2].to_owned() };
                (f[0].trim().to_owned(), Live { state: f[1].into(), reason, elapsed: f[3].into(), limit: f[4].into(), nodes: f[5].into() })
            })
        })
        .collect()
}

/// A job as the tab shows it: live from squeue, else ended by its files,
/// else by what `scontrol` still remembers, kept in <id>.state once read.
fn job_of(root: &Path, rec: JobRecord, live: &std::collections::HashMap<String, Live>) -> SlurmJob {
    let dir = root.join(DIR);
    let file = |ext: &str| -> PathBuf { dir.join(format!("{}.{ext}", rec.id)) };
    let log = file("log");
    let out = if log.is_file() { log.display().to_string() } else { String::new() };
    if let Some(l) = live.get(&rec.id) {
        return SlurmJob { state: l.state.clone(), reason: l.reason.clone(), elapsed: l.elapsed.clone(), limit: l.limit.clone(), nodes: l.nodes.clone(), exit: None, out, rec };
    }
    let exit = std::fs::read_to_string(file("exit")).ok().and_then(|s| s.trim().parse::<i32>().ok());
    let state = match exit {
        Some(0) => "COMPLETED".to_owned(),
        Some(_) => "FAILED".to_owned(),
        None => match std::fs::read_to_string(file("state")) {
            Ok(s) if !s.trim().is_empty() => s.trim().to_owned(),
            _ => match remembered(&rec.id) {
                Some(s) => {
                    if !matches!(s.as_str(), "PENDING" | "RUNNING" | "CONFIGURING" | "COMPLETING") {
                        let _ = std::fs::write(file("state"), &s);
                    }
                    s
                }
                None => "ENDED".to_owned(),
            },
        },
    };
    SlurmJob { state, exit, out, rec, ..Default::default() }
}

/// The state `scontrol` still holds for a job that has left the queue.
fn remembered(id: &str) -> Option<String> {
    let o = Command::new("scontrol").args(["show", "job", "-o", id]).output().ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&o.stdout);
    text.split_whitespace().find_map(|w| w.strip_prefix("JobState=")).map(str::to_owned)
}

/// The partitions, or None when there is no Slurm to ask.
fn partitions() -> Option<Vec<Partition>> {
    let o = Command::new("sinfo").args(["-h", "-o", "%P|%a|%l|%D|%c|%m|%t|%G"]).output().ok().filter(|o| o.status.success())?;
    Some(parse_partitions(&String::from_utf8_lossy(&o.stdout)))
}

/// sinfo prints one row per partition and node state; sum them per partition.
fn parse_partitions(text: &str) -> Vec<Partition> {
    let mut out: Vec<Partition> = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 7 {
            continue;
        }
        // %G: "gpu:1(S:0)", "gpu:a100:2,shard:8", "(null)".
        let gpus: u32 = f.get(7).map_or(0, |g| g.split(',').filter(|r| r.starts_with("gpu")).filter_map(|r| r.split('(').next()?.rsplit(':').next()?.parse::<u32>().ok()).sum());
        let default = f[0].ends_with('*');
        let name = f[0].trim_end_matches('*').to_owned();
        let nodes: u32 = f[3].trim().parse().unwrap_or(0);
        let idle = if matches!(f[6].trim(), "idle" | "mix") { nodes } else { 0 };
        let cpus: u32 = f[4].trim().trim_end_matches('+').parse().unwrap_or(0);
        let mem_mb: u64 = f[5].trim().trim_end_matches('+').parse().unwrap_or(0);
        match out.iter_mut().find(|p| p.name == name) {
            Some(p) => {
                p.nodes += nodes;
                p.free_nodes += idle;
                p.cpus = p.cpus.max(cpus);
                p.mem_mb = p.mem_mb.max(mem_mb);
                p.gpus = p.gpus.max(gpus);
            }
            None => out.push(Partition { name, default, up: f[1] == "up", time_limit: f[2].into(), nodes, free_nodes: idle, cpus, mem_mb, gpus }),
        }
    }
    out
}

/// Against the machine's real cluster, in a throwaway project under
/// ~/.cache/cove-test: `cargo test --release slurm_live -- --ignored`.
#[cfg(test)]
mod slurm_live {
    use super::*;

    fn wait_end(dir: &str, id: &str) -> SlurmJob {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(240);
        loop {
            let v = view(dir).expect("view");
            let j = v.jobs.into_iter().find(|j| j.rec.id == id).expect("listed");
            if !matches!(j.state.as_str(), "PENDING" | "RUNNING" | "CONFIGURING" | "COMPLETING") {
                return j;
            }
            assert!(std::time::Instant::now() < until, "still {}", j.state);
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
    }

    #[test]
    #[ignore]
    fn a_job_runs_in_the_projects_stack_fails_honestly_and_cancels() {
        let root = PathBuf::from(super::super::home()).join(".cache/cove-test/slurm-jobs");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".cove")).unwrap();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/templates/starters/_cove/stack.sh"), root.join(".cove/stack.sh")).unwrap();
        let dir = root.display().to_string();
        assert!(view(&dir).unwrap().here, "no Slurm on this machine");

        let ok = submit(&dir, &JobSpec { name: "py version".into(), command: "python3 -c 'import sys; print(\"python\", sys.version.split()[0])'\necho \"cpus=$SLURM_CPUS_PER_TASK\"".into(), lang: "python".into(), cpus: 2, mem_gb: 1, minutes: 5, ..Default::default() }).expect("submitted");
        let j = wait_end(&dir, &ok.id);
        let out = log(&dir, &ok.id).unwrap().text;
        assert_eq!((j.state.as_str(), j.exit), ("COMPLETED", Some(0)), "{out}");
        assert!(out.contains("python 3.") && out.contains("cpus=2") && out.contains("exited 0"), "{out}");

        // A GPU where the partition has one, and the commit the job ran from.
        if view(&dir).unwrap().partitions.iter().any(|p| p.gpus > 0) {
            let git = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&root).args(a).output().unwrap().status.success(), "git {a:?}");
            git(&["init", "-q"]);
            git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "t"]);
            let g = submit(&dir, &JobSpec { command: "echo \"gpus=${CUDA_VISIBLE_DEVICES:-none} ${SLURM_JOB_GPUS:-}\"".into(), gpus: 1, ..Default::default() }).expect("submitted");
            let j = wait_end(&dir, &g.id);
            let out = log(&dir, &g.id).unwrap().text;
            assert_eq!((j.state.as_str(), j.exit), ("COMPLETED", Some(0)), "{out}");
            assert!(!out.contains("gpus=none"), "no GPU given: {out}");
            assert!(j.rec.commit.split('+').next().is_some_and(|c| c.len() == 12), "commit: {:?}", j.rec.commit);
        }

        // Picked modules load in turn; one that does not stops the job before its command.
        let picked = submit(&dir, &JobSpec { command: "Rscript -e 'cat(R.version.string, \"\\n\")'".into(), modules: "env/r4.6_py3.13-release".into(), ..Default::default() }).expect("submitted");
        let j = wait_end(&dir, &picked.id);
        let out = log(&dir, &picked.id).unwrap().text;
        assert_eq!((j.state.as_str(), j.exit), ("COMPLETED", Some(0)), "{out}");
        assert!(out.contains("modules: env/r4.6_py3.13-release") && out.contains("R version 4.6"), "{out}");
        let missing = submit(&dir, &JobSpec { command: "echo should-not-run".into(), modules: "env/r4.6_py3.13-release NoSuchModule/1.0".into(), ..Default::default() }).expect("submitted");
        let j = wait_end(&dir, &missing.id);
        let out = log(&dir, &missing.id).unwrap().text;
        assert_eq!(j.exit, Some(127), "{out}");
        assert!(out.contains("NoSuchModule/1.0 did not load") && !out.contains("should-not-run\n"), "{out}");

        let bad = submit(&dir, &JobSpec { command: "echo going; exit 3".into(), lang: "shell".into(), ..Default::default() }).expect("submitted");
        let j = wait_end(&dir, &bad.id);
        assert_eq!((j.state.as_str(), j.exit), ("FAILED", Some(3)));

        let long = submit(&dir, &JobSpec { command: "sleep 600".into(), lang: "shell".into(), ..Default::default() }).expect("submitted");
        cancel(&dir, &long.id).expect("cancelled");
        assert_eq!(wait_end(&dir, &long.id).state, "CANCELLED");
        assert!(cancel(&dir, "1").is_err(), "not this project's job");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinfo_and_squeue_rows_read_back() {
        let p = parse_partitions("debug*|up|infinite|1|24|30900|idle\ngpu|up|2-00:00:00|2|16|64000|alloc\ngpu|up|2-00:00:00|1|16|64000|idle\n");
        let g = parse_partitions("debug*|up|infinite|1|24|30900|idle|gpu:1(S:0)\na100|up|infinite|1|64|500000|mix|gpu:a100:4,shard:8\ncpu|up|infinite|1|8|1000|idle|(null)\n");
        assert_eq!(g.iter().map(|p| p.gpus).collect::<Vec<_>>(), [1, 4, 0]);
        assert!(script(Path::new("/srv/p"), &JobSpec { command: "nvidia-smi".into(), gpus: 1, ..Default::default() }).contains("#SBATCH --gres=gpu:1\n"));
        assert_eq!(p.len(), 2);
        assert!(p[0].default && p[0].up && p[0].name == "debug" && p[0].cpus == 24 && p[0].free_nodes == 1);
        assert_eq!((p[1].nodes, p[1].free_nodes, p[1].time_limit.as_str()), (3, 1, "2-00:00:00"));
        let q = parse_queue("812|PENDING|Resources|0:00|1:00:00|\n813|RUNNING|None|0:12|1:00:00|node1\n");
        assert_eq!(q["812"].reason, "Resources");
        assert_eq!((q["813"].state.as_str(), q["813"].reason.as_str(), q["813"].nodes.as_str()), ("RUNNING", "", "node1"));
    }

    #[test]
    fn the_script_asks_for_what_was_picked_and_loads_the_stack() {
        let spec = JobSpec { name: "fit model\n#SBATCH --x".into(), command: "Rscript fit.R".into(), lang: "r".into(), partition: "debug".into(), cpus: 4, mem_gb: 8, minutes: 90, ..Default::default() };
        let s = script(Path::new("/srv/p"), &spec);
        assert!(s.contains("#SBATCH --job-name=fit_model#SBATCH_--x\n"), "a name cannot start a second directive: {s}");
        assert!(s.contains("#SBATCH --cpus-per-task=4\n#SBATCH --mem=8G\n#SBATCH --time=90\n"));
        assert!(s.contains("#SBATCH --output=/srv/p/.cove/run/jobs/%j.log"));
        assert!(s.contains(".cove/$lang/env.sh") && s.contains("stack_ml env/r4.6_py3.13-release R"));
        assert!(s.contains("(\nRscript fit.R\n)"));
        let shell = script(Path::new("/srv/p"), &JobSpec { command: "make".into(), lang: "shell".into(), ..Default::default() });
        assert!(shell.contains("lang=\n") && !shell.contains("--mem") && !shell.contains("--time"));
        // Picked modules are loaded one by one and the language is not read;
        // a word that is not a module name never reaches the script.
        let picked = script(Path::new("/srv/p"), &JobSpec { command: "Rscript fit.R".into(), lang: "r".into(), modules: "env/r4.6_py3.13-release GDAL/3.10.0 $(rm -rf ~)".into(), ..Default::default() });
        assert!(picked.contains("mods=\"env/r4.6_py3.13-release GDAL/3.10.0\"\nlang=\n"), "{picked}");
        assert!(!picked.contains("rm -rf"));
    }
}
