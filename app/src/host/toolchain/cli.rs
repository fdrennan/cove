//! `cove tools`: the toolchain manager for agents and terminals, the same
//! code the editor's Format and Problems use (toolchain.rs).
//!
//!   cove tools which FILE            the file's toolchain, every role
//!   cove tools format FILE [--check] format in place (--check: say if it would change)
//!   cove tools check FILE [--json]   diagnostics, one per line: file:line:col: severity: message [code]
//!   cove tools test [DIR]            the project's tests
//!   cove tools build [DIR]           the project's build
//!   cove tools matrix [--json] [LANG...]   prove each role works, by running it
//!   cove tools registry              the registry, as JSON
//!
//! Exit status: 0 when the tool passed (no error diagnostics, tests passed,
//! format clean or written), 1 when it did not, 2 when no tool fills the role.

use crate::api::ToolRun;

fn print_run(r: &ToolRun) -> i32 {
    if let Some(why) = &r.missing {
        println!("no tool: {why}");
        return 2;
    }
    if !r.output.is_empty() {
        println!("{}", r.output);
    }
    i32::from(!r.ok)
}

pub fn cli(args: &[String]) -> i32 {
    let a = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let flag = |f: &str| args.iter().any(|x| x == f);
    // The first argument after the verb that is not a flag; flags go anywhere.
    let path = |_: usize| std::path::absolute(args.iter().skip(1).find(|x| !x.starts_with("--")).map_or(".", String::as_str)).unwrap_or_default();
    let r: Result<i32, String> = (|| match a(0) {
        "registry" => {
            println!("{}", super::registry_json());
            Ok(0)
        }
        "which" => {
            let t = super::toolchain(&path(1))?;
            println!("{} ({}) in {}\nmodules: {}", t.name, t.language, t.project, if t.modules.is_empty() { "none" } else { &t.modules });
            for r in &t.roles {
                println!("  {:<16} {}", r.role, r.missing.as_ref().map(|m| format!("missing - {m}")).unwrap_or_else(|| r.tool.clone()));
            }
            Ok(0)
        }
        "format" => {
            let p = path(1);
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let r = super::format(&p, &text)?;
            if r.missing.is_some() || !r.ok {
                return Ok(print_run(&r));
            }
            let new = r.text.unwrap_or_default();
            if new == text {
                println!("{}: already formatted ({})", p.display(), r.tool);
                Ok(0)
            } else if flag("--check") {
                println!("{}: would be reformatted by {}", p.display(), r.tool);
                Ok(1)
            } else {
                std::fs::write(&p, new).map_err(|e| format!("{}: {e}", p.display()))?;
                println!("{}: formatted by {}", p.display(), r.tool);
                Ok(0)
            }
        }
        "check" => {
            let r = super::diagnose(&path(1))?;
            if flag("--json") {
                println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
                return Ok(if r.missing.is_some() { 2 } else { i32::from(!r.ok) });
            }
            if r.missing.is_none() {
                for d in &r.diagnostics {
                    println!("{}:{}:{}: {}: {}{}", d.file, d.line, d.column, d.severity, d.message, if d.code.is_empty() { String::new() } else { format!(" [{}]", d.code) });
                }
                if r.diagnostics.is_empty() && r.ok {
                    println!("no problems ({}, {:.1} s)", r.tool, r.seconds);
                }
            }
            Ok(print_run(&r))
        }
        "test" | "build" => {
            let r = super::test(&path(1), a(0))?;
            let code = print_run(&r);
            if r.missing.is_none() {
                println!("{} {} in {:.1} s", r.tool, if r.ok { "passed" } else { "FAILED" }, r.seconds);
            }
            Ok(code)
        }
        "matrix" => {
            let only: Vec<&str> = args[1..].iter().map(String::as_str).filter(|x| !x.starts_with("--")).collect();
            let rows = super::matrix::run(&only);
            if flag("--json") {
                println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
            } else {
                print!("{}", super::matrix::markdown(&rows));
            }
            Ok(0)
        }
        _ => Err("cove tools which|format|check|test|build FILE-OR-DIR, matrix [--json] [LANG...], registry".into()),
    })();
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("tools: {e}");
            1
        }
    }
}
