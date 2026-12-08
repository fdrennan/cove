//! The capability matrix, measured: each role of each language run on a
//! small project with a planted problem. A formatter must change the sample,
//! a diagnose tool must find the planted error, a language server must answer
//! `initialize`, a debug adapter must answer DAP `initialize`, and tests must
//! pass. A tool whose executable exists but does none of that is "fails",
//! never "works" (brief, 2026-12-08: "Do not report a capability as
//! implemented merely because its executable exists").

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use super::{lsp_once::Session, role, Lang};

#[derive(Serialize, Clone)]
pub struct Row {
    pub language: String,
    pub role: String,
    pub tool: String,
    /// works, fails, missing or not probed.
    pub status: String,
    pub detail: String,
    pub seconds: f32,
}

/// A sample project per language: its files, the file each probe uses, and
/// for format the text to format.
struct Sample {
    files: &'static [(&'static str, &'static str)],
    format: (&'static str, &'static str),
    diagnose: &'static str,
}

fn sample(id: &str) -> Option<Sample> {
    Some(match id {
        "rust" => Sample {
            files: &[("Cargo.toml", "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), ("src/main.rs", "fn main() {\n    let unused = 5;\n}\n\n#[test]\nfn adds() {\n    assert_eq!(1 + 1, 2);\n}\n")],
            format: ("src/main.rs", "fn main(){let x=1;println!(\"{}\",x)}\n"),
            diagnose: "src/main.rs",
        },
        "r" => Sample {
            files: &[("DESCRIPTION", "Package: sample\nVersion: 0.1.0\nTitle: Sample\nDescription: A sample.\nLicense: MIT\n"), ("R/a.R", "f<-function(x){x+1}\n"), ("tests/testthat/test-a.R", "test_that(\"adds\", {\n  expect_equal(1 + 1, 2)\n})\n")],
            format: ("R/a.R", "f<-function(x){x+1}\n"),
            diagnose: "R/a.R",
        },
        "python" => Sample {
            files: &[("pyproject.toml", "[project]\nname = \"sample\"\nversion = \"0.1.0\"\n"), ("src/a.py", "def f(x: int) -> int:\n    return x + \"a\"\n"), ("tests/test_a.py", "def test_adds():\n    assert 1 + 1 == 2\n")],
            format: ("src/a.py", "def f( x ):\n  return x+1\n"),
            diagnose: "src/a.py",
        },
        "julia" => Sample {
            files: &[
                ("Project.toml", "name = \"Sample\"\nuuid = \"3d6e1f2a-6c1b-4b8e-9a51-7f1c2d3e4f50\"\nversion = \"0.1.0\"\n\n[extras]\nTest = \"8dfed614-e22c-5e08-85e1-65c5234f0b40\"\n\n[targets]\ntest = [\"Test\"]\n"),
                ("src/Sample.jl", "module Sample\nadd(x) = x + 1\nend\n"),
                ("src/broken.jl", "function f(x)\n    x + 1\nend\nfunction g(\n"),
                ("test/runtests.jl", "using Test\n@test 1 + 1 == 2\n"),
            ],
            format: ("src/Sample.jl", "module Sample\nadd(x)=x+1\nend\n"),
            diagnose: "src/broken.jl",
        },
        "typescript" => Sample {
            files: &[("package.json", "{ \"name\": \"sample\", \"type\": \"module\" }\n"), ("src/a.ts", "const x: number = \"s\";\nexport { x };\n"), ("test/a.test.mjs", "import { test } from 'node:test';\nimport assert from 'node:assert';\ntest('adds', () => assert.equal(1 + 1, 2));\n")],
            format: ("src/a.ts", "const x:number=1\n"),
            diagnose: "src/a.ts",
        },
        "javascript" => Sample {
            files: &[("package.json", "{ \"name\": \"sample\", \"type\": \"module\" }\n"), ("src/a.js", "const n = 1;\nn.missing();\n"), ("test/a.test.mjs", "import { test } from 'node:test';\nimport assert from 'node:assert';\ntest('adds', () => assert.equal(1 + 1, 2));\n")],
            format: ("src/a.js", "const x=1\n"),
            diagnose: "src/a.js",
        },
        "html" => Sample { files: &[("index.html", "<!doctype html>\n<html><body><div><p>hi</p></div></body></html>\n")], format: ("index.html", "<div><p>hi</p><ul><li>a</li></ul></div>\n"), diagnose: "index.html" },
        "css" => Sample { files: &[("style.css", "a { colr: red; }\n")], format: ("style.css", "a{color:red}\n"), diagnose: "style.css" },
        "json" => Sample { files: &[("data.json", "{ \"a\": 1, }\n")], format: ("data.json", "{\"a\":1,\"b\":[1,2]}\n"), diagnose: "data.json" },
        "quarto" => Sample { files: &[("_quarto.yml", "project:\n  type: default\n"), ("index.qmd", "---\ntitle: Sample\n---\n\nHello.\n")], format: ("index.qmd", ""), diagnose: "index.qmd" },
        "shell" => Sample { files: &[("a.sh", "echo hi\nif then\n")], format: ("a.sh", "if true;then echo hi;fi\n"), diagnose: "a.sh" },
        "c" => Sample { files: &[("a.c", "int main(void) { int x = ; return 0; }\n")], format: ("a.c", "int  main( ){return 0;}\n"), diagnose: "a.c" },
        _ => return None,
    })
}

fn row(lang: &Lang, role_name: &str, tool: &str, status: &str, detail: impl Into<String>, t0: Instant) -> Row {
    Row { language: lang.id.clone(), role: role_name.into(), tool: tool.into(), status: status.into(), detail: detail.into(), seconds: t0.elapsed().as_secs_f32() }
}

/// Every language (or the ones in `only`), every role.
pub fn run(only: &[&str]) -> Vec<Row> {
    let mut out = Vec::new();
    for lang in super::registry().iter().filter(|l| only.is_empty() || only.contains(&l.id.as_str())) {
        out.extend(probe(lang));
    }
    out
}

fn probe(lang: &Lang) -> Vec<Row> {
    let Some(s) = sample(&lang.id) else { return Vec::new() };
    let dir = super::cache_root().join("matrix").join(&lang.id);
    let _ = std::fs::remove_dir_all(&dir);
    for (p, body) in s.files {
        let f = dir.join(p);
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, body);
    }
    let mut rows = Vec::new();
    // The environment first: the language's modules load and its own check
    // passes. A role that fails after this one passed is the tool, not the env.
    let t0 = Instant::now();
    rows.push(match super::shell(lang, &Value::Null, &lang.check, &dir, None).and_then(|sh| super::exec(&sh, None, Duration::from_secs(120))) {
        Ok((0, out, _)) => row(lang, "environment", &super::modules_for(lang, &Value::Null, &dir), "works", out.lines().next().unwrap_or("").trim().to_owned(), t0),
        Ok((_, out, err)) => row(lang, "environment", &super::modules_for(lang, &Value::Null, &dir), "fails", super::tail(&format!("{out}{err}"), 3), t0),
        Err(e) => row(lang, "environment", "", "fails", e, t0),
    });
    for name in super::ROLES {
        let t0 = Instant::now();
        let r = role(lang, name);
        let tool = r.map(super::tool_name).unwrap_or_default();
        if let Some(why) = super::missing(r) {
            if r.is_some() {
                rows.push(row(lang, name, "", "missing", why, t0));
            }
            continue;
        }
        let r = r.unwrap();
        let res: Result<(bool, String), String> = match name {
            "format" if s.format.1.is_empty() => Ok((false, "no sample".into())),
            "format" => super::format(&dir.join(s.format.0), s.format.1).map(|t| match (t.ok, t.text) {
                (true, Some(new)) if new != s.format.1 => (true, format!("reformatted {} ({} -> {} bytes)", s.format.0, s.format.1.len(), new.len())),
                (true, _) => (false, "ran, but left the sample unchanged".into()),
                (false, _) => (false, t.output.lines().last().unwrap_or("failed").to_owned()),
            }),
            "diagnose" => super::diagnose(&dir.join(s.diagnose)).map(|t| match t.diagnostics.first() {
                Some(d) => (true, format!("found {} in the sample: {}:{} {}", t.diagnostics.len(), d.line, d.column, d.message.chars().take(70).collect::<String>())),
                None => (false, if t.output.is_empty() { "found nothing in a sample with a planted error".into() } else { t.output.lines().last().unwrap_or("").to_owned() }),
            }),
            "language_server" => super::shell_for_server(lang, &dir).and_then(|sh| {
                let (sess, init) = Session::start(&sh, &dir, json!({ "provideFormatter": true }))?;
                sess.shutdown();
                let caps: Vec<&str> = ["completionProvider", "hoverProvider", "signatureHelpProvider", "definitionProvider", "referencesProvider", "documentSymbolProvider", "renameProvider", "codeActionProvider", "documentFormattingProvider", "inlayHintProvider", "diagnosticProvider", "semanticTokensProvider"]
                    .into_iter().filter(|c| { let v = &init["capabilities"][*c]; !v.is_null() && *v != json!(false) }).collect();
                Ok((true, format!("initialized; offers {}", caps.iter().map(|c| c.trim_end_matches("Provider")).collect::<Vec<_>>().join(", "))))
            }),
            "test" | "build" => match r.get("run") {
                None => {
                    rows.push(row(lang, name, &tool, "not probed", r.get("note").and_then(Value::as_str).unwrap_or("nothing to run"), t0));
                    continue;
                }
                Some(_) => super::test(&dir.join(s.diagnose), name).map(|t| (t.ok && t.missing.is_none(), t.missing.unwrap_or_else(|| format!("{} in the sample project{}", if t.ok { "passed" } else { "failed" }, if t.ok { String::new() } else { format!(": {}", t.output.lines().last().unwrap_or("")) })))),
            },
            "debug" => match r.get("adapter").and_then(Value::as_str) {
                Some(cmd) => dap_initialize(lang, r, cmd, &dir),
                None => {
                    rows.push(row(lang, name, &tool, "not probed", r.get("note").and_then(Value::as_str).unwrap_or("no stdio adapter to ask"), t0));
                    continue;
                }
            },
            _ => {
                rows.push(row(lang, name, &tool, "not probed", "a Cove session or terminal; not run here", t0));
                continue;
            }
        };
        rows.push(match res {
            Ok((true, d)) => row(lang, name, &tool, "works", d, t0),
            Ok((false, d)) => row(lang, name, &tool, "fails", d, t0),
            Err(e) => row(lang, name, &tool, "fails", e, t0),
        });
    }
    rows
}

/// A debug adapter started over stdio and asked DAP `initialize`.
fn dap_initialize(lang: &Lang, r: &Value, cmd: &str, dir: &Path) -> Result<(bool, String), String> {
    let sh = super::shell(lang, r, cmd, dir, None)?;
    let mut child = Command::new("bash").args(["-c", &sh]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let body = json!({ "seq": 1, "type": "request", "command": "initialize", "arguments": { "clientID": "cove", "adapterID": lang.id, "linesStartAt1": true, "columnsStartAt1": true, "pathFormat": "path" } }).to_string();
    let mut stdin = child.stdin.take().unwrap();
    let _ = stdin.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    let _ = stdin.flush();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || loop {
        let mut len = 0usize;
        loop {
            let mut l = String::new();
            if out.read_line(&mut l).unwrap_or(0) == 0 {
                return;
            }
            if l.trim().is_empty() {
                break;
            }
            if let Some(n) = l.trim().strip_prefix("Content-Length:") {
                len = n.trim().parse().unwrap_or(0);
            }
        }
        let mut b = vec![0; len];
        if out.read_exact(&mut b).is_err() {
            return;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&b) {
            if tx.send(v).is_err() {
                return;
            }
        }
    });
    let t0 = Instant::now();
    let res = loop {
        let Some(left) = Duration::from_secs(30).checked_sub(t0.elapsed()) else { break Err("no answer to DAP initialize in 30 s".to_owned()) };
        match rx.recv_timeout(left) {
            Ok(m) if m["type"] == "response" && m["command"] == "initialize" => {
                let caps: Vec<String> = m["body"].as_object().map(|o| o.iter().filter(|(_, v)| **v == json!(true)).map(|(k, _)| k.trim_start_matches("supports").to_owned()).take(8).collect()).unwrap_or_default();
                break Ok((m["success"] == true, format!("answered DAP initialize; supports {}", caps.join(", "))));
            }
            Ok(_) => continue,
            Err(_) => break Err("the adapter exited or did not answer DAP initialize".into()),
        }
    };
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    res
}

/// The matrix as Markdown: one row per language, one column per role.
pub fn markdown(rows: &[Row]) -> String {
    let mut s = String::from("| Language | Environment | Format | Diagnose | Language server | Test | Build | Debug | REPL |\n|---|---|---|---|---|---|---|---|---|\n");
    let mut langs: Vec<&str> = rows.iter().map(|r| r.language.as_str()).collect();
    langs.dedup();
    for l in langs {
        let name = super::language(l).map(|x| x.name.clone()).unwrap_or_default();
        let cell = |role: &str| {
            rows.iter().find(|r| r.language == l && r.role == role).map(|r| match r.status.as_str() {
                "works" if r.role == "environment" => "**loads**".to_owned(),
                "works" => format!("**works**: {}", r.tool),
                "fails" => format!("FAILS: {}", r.tool),
                "missing" => "missing".to_owned(),
                _ => format!("not probed: {}", r.tool),
            }).unwrap_or_else(|| "-".into())
        };
        s.push_str(&format!("| {name} | {} | {} | {} | {} | {} | {} | {} | {} |\n", cell("environment"), cell("format"), cell("diagnose"), cell("language_server"), cell("test"), cell("build"), cell("debug"), cell("repl")));
    }
    s.push_str("\nWhat each probe saw:\n\n");
    for r in rows.iter().filter(|r| r.status != "not probed") {
        s.push_str(&format!("- {} {}: {} - {} ({:.1} s)\n", r.language, r.role, r.status, r.detail, r.seconds));
    }
    s
}
