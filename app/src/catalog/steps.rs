//! The catalog's build steps, each build once.
//!
//! A run on a build machine lists every step the machine ever recorded, its
//! own and those of all the runs before it, so the file repeats its history
//! once per run: 1,682,103 rows for 42,229 builds on 2026-12-23, 36.7 of its
//! 43.5 MB, which every browser downloaded, parsed and indexed (2.8 s of a
//! still window on a desktop, longer in a page). `fold` keeps one row a
//! build. The server sends the folded file (server.rs software_response) and
//! the reader folds what it is given (ui/software.rs parse), so a catalog from
//! an older server, or one already folded, reads the same.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Parallel columns, a row a step.
#[derive(Serialize, Deserialize, Default)]
pub struct Steps {
    /// The software, an index into the catalog's items.
    #[serde(default)]
    pub i: Vec<u32>,
    /// The run that built it.
    #[serde(default)]
    pub r: Vec<u32>,
    /// Its start, in seconds from the catalog's t0, and how long it took.
    #[serde(default)]
    pub t: Vec<i64>,
    #[serde(default)]
    pub d: Vec<i64>,
    /// `d` done, `f` failed, `s` stopped, `r` running.
    #[serde(default)]
    pub s: String,
    /// Its manifest, an index into the catalog's sets; -1 not recorded.
    #[serde(default)]
    pub m: Vec<i32>,
}

/// A run: the machine it ran on, and its id, which begins with its time.
pub struct Run<'a> {
    pub bx: usize,
    pub id: &'a str,
}

/// How much a status settles: finished outranks failed, stopped, running.
fn rank(s: u8) -> u8 {
    match s {
        b'd' => 3,
        b'f' => 2,
        b's' => 1,
        _ => 0,
    }
}

impl Steps {
    /// One row per (machine, software, start), in the order they came. The
    /// oldest run that lists a build is the one that made it; its outcome is
    /// the most settled one recorded, as the newest run has it.
    pub fn fold(&mut self, runs: &[Run]) {
        let n = self.i.len().min(self.r.len()).min(self.t.len()).min(self.d.len()).min(self.s.len());
        let s = self.s.as_bytes();
        let id = |r: u32| runs.get(r as usize).map_or("", |x| x.id);
        let mut at: HashMap<(usize, u32, i64), usize> = HashMap::new();
        let mut out = Steps::default();
        let mut outcome: Vec<u8> = Vec::new();
        // The run each kept outcome was read from.
        let mut from: Vec<u32> = Vec::new();
        let has_m = !self.m.is_empty();
        for k in 0..n {
            let (r, m) = (self.r[k], self.m.get(k).copied().unwrap_or(-1));
            let key = (runs.get(r as usize).map_or(usize::MAX, |x| x.bx), self.i[k], self.t[k]);
            let j = *at.entry(key).or_insert(out.i.len());
            if j == out.i.len() {
                out.i.push(self.i[k]);
                out.r.push(r);
                out.t.push(self.t[k]);
                out.d.push(self.d[k]);
                outcome.push(s[k]);
                from.push(r);
                if has_m {
                    out.m.push(m);
                }
                continue;
            }
            if id(r) < id(out.r[j]) {
                out.r[j] = r;
            }
            if (rank(s[k]), id(r)) > (rank(outcome[j]), id(from[j])) {
                outcome[j] = s[k];
                out.d[j] = self.d[k];
                from[j] = r;
                if has_m && m >= 0 {
                    out.m[j] = m;
                }
            }
            if has_m && out.m[j] < 0 {
                out.m[j] = m;
            }
        }
        // ASCII statuses, taken byte by byte from a str.
        out.s = outcome.into_iter().map(char::from).collect();
        *self = out;
    }
}

/// The catalog file with its steps folded, everything else as it was.
#[cfg(not(target_arch = "wasm32"))]
pub fn compact(bytes: &[u8]) -> Result<Vec<u8>, String> {
    #[derive(Serialize, Deserialize)]
    struct File {
        steps: Steps,
        #[serde(flatten)]
        rest: serde_json::Map<String, serde_json::Value>,
    }
    let mut f: File = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let none = Vec::new();
    let runs: Vec<Run> = f
        .rest
        .get("runs")
        .and_then(|v| v.as_array())
        .unwrap_or(&none)
        .iter()
        .map(|r| Run { bx: r["box"].as_u64().unwrap_or(0) as usize, id: r["id"].as_str().unwrap_or("") })
        .collect();
    f.steps.fold(&runs);
    serde_json::to_vec(&f).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNS: [Run; 3] = [Run { bx: 0, id: "20261002T0" }, Run { bx: 0, id: "20261001T0" }, Run { bx: 1, id: "20261001T0" }];

    #[test]
    fn a_build_counts_once_and_belongs_to_the_run_that_made_it() {
        // Software 7 started at 10 on machine 0, listed by both its runs;
        // machine 1's at the same second is another build.
        let mut st = Steps { i: vec![7, 7, 7, 8], r: vec![0, 1, 2, 0], t: vec![10, 10, 10, 20], d: vec![5, 4, 5, 1], s: "dsdf".into(), m: vec![-1, 2, -1, 3] };
        st.fold(&RUNS);
        assert_eq!((st.i.clone(), st.r.clone(), st.t.clone()), (vec![7, 7, 8], vec![1, 2, 0], vec![10, 10, 20]));
        assert_eq!((st.d.clone(), st.s.as_str(), st.m.clone()), (vec![5, 5, 1], "ddf", vec![2, -1, 3]), "finished outranks stopped; a recorded manifest is kept");
        let (i, s) = (st.i.clone(), st.s.clone());
        st.fold(&RUNS);
        assert_eq!((st.i, st.s), (i, s), "folding again changes nothing");
    }

    #[test]
    fn the_file_keeps_everything_but_the_copies() {
        let file = br#"{"schema":1,"hash":"h","new_field":[1],"runs":[{"box":0,"id":"a"},{"box":0,"id":"b"}],"steps":{"i":[1,1],"r":[0,1],"t":[3,3],"d":[2,2],"s":"dd"}}"#;
        let v: serde_json::Value = serde_json::from_slice(&compact(file).unwrap()).unwrap();
        assert_eq!((&v["hash"], &v["new_field"][0], &v["steps"]["i"], &v["steps"]["s"]), (&"h".into(), &1.into(), &serde_json::json!([1]), &"d".into()));
    }

    /// The live file: `cargo test the_live_catalog -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_live_catalog() {
        let b = std::fs::read("/srv/ndexr/software/catalog.json").unwrap();
        let t = std::time::Instant::now();
        let c = compact(&b).unwrap();
        println!("{} -> {} bytes in {:?}", b.len(), c.len(), t.elapsed());
        assert!(c.len() * 2 < b.len());
    }
}
