//! R calls as the editor reads them, the same on both sides: the call the
//! cursor is in (argument completion on the host, argument hints in the
//! editor) and the name a click or a hover lands on (boxcomplete.rs `resolve`).

/// The call the end of `upto` is inside: its callee (`app$ui_app`, `f`),
/// the argument names already given, and the bare word being typed as the
/// next argument. None outside a call, or where the argument being typed is
/// not a bare name (`x = 1`, `f(a + `).
pub fn call_before(upto: &str) -> Option<(String, Vec<String>, String)> {
    let chars: Vec<char> = upto.chars().collect();
    let (open, callee) = open_call(&chars)?;
    // The arguments so far, at the call's own level.
    let inside: String = chars[open + 1..].iter().collect();
    let (mut parts, mut cur, mut d) = (Vec::new(), String::new(), 0i32);
    for c in inside.chars() {
        match c {
            '(' | '[' | '{' => d += 1,
            ')' | ']' | '}' => d -= 1,
            ',' if d == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    let given: Vec<String> = parts.iter().filter_map(|p| p.split_once('=').map(|(n, _)| n.trim().trim_matches('`').to_owned())).filter(|n| !n.is_empty() && !n.contains(char::is_whitespace)).collect();
    let partial = cur.trim_start().to_owned();
    if !partial.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
        return None;
    }
    Some((callee, given, partial))
}


/// The callee of the call the end of `upto` is inside, whatever is being
/// typed as its argument: what an argument hint is about.
pub fn callee_before(upto: &str) -> Option<String> {
    let chars: Vec<char> = upto.chars().collect();
    open_call(&chars).map(|(_, c)| c)
}

/// The unclosed `(` the end of `chars` is inside, and the name before it.
fn open_call(chars: &[char]) -> Option<(usize, String)> {
    let (mut depth, mut open) = (0i32, None);
    let mut quote: Option<char> = None;
    // Back to the bracket the cursor is inside, strings skipped.
    let mut i = chars.len();
    while i > 0 {
        i -= 1;
        let c = chars[i];
        if let Some(q) = quote {
            if c == q && (i == 0 || chars[i - 1] != '\\') {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' => {
                if depth == 0 {
                    if c == '(' {
                        open = Some(i);
                    }
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let open = open?;
    let name_part = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
    let mut a = open;
    while a > 0 && name_part(chars[a - 1]) {
        a -= 1;
    }
    let callee: String = chars[a..open].iter().collect();
    if callee.is_empty() || callee.starts_with(|c: char| c.is_ascii_digit() || c == '$') {
        return None;
    }
    Some((open, callee))
}

/// The name under (or just before) char `at`, as R writes a reference to
/// one: `app$ui_app`, `pkg::name`, `log_info` - the whole of `alias$name`
/// wherever in it the cursor is (hover, Ctrl+click, F2 / F12).
pub fn name_at(text: &str, at: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '$' || c == ':';
    let at = at.min(chars.len());
    let mut a = at;
    while a > 0 && part(chars[a - 1]) {
        a -= 1;
    }
    let mut b = at;
    while b < chars.len() && part(chars[b]) {
        b += 1;
    }
    let w: String = chars[a..b].iter().collect();
    let w = w.trim_matches(|c| c == '.' || c == ':' || c == '$');
    let w = if w.contains(':') && !w.contains("::") { w.rsplit(':').next().unwrap_or(w) } else { w };
    (!w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit())).then(|| w.to_owned())
}

/// Which argument of its call the end of `upto` is in, 0-based: what an
/// argument hint shows in bold.
pub fn arg_index(upto: &str) -> usize {
    let (mut d, mut n) = (0i32, 0usize);
    for c in upto.chars().rev() {
        match c {
            ')' | ']' | '}' => d += 1,
            '(' | '[' | '{' => {
                if d == 0 {
                    break;
                }
                d -= 1;
            }
            ',' if d == 0 => n += 1,
            _ => {}
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_call_the_cursor_is_in() {
        assert_eq!(call_before("app$ui_app(\"app\", req"), Some(("app$ui_app".into(), vec![], "req".into())));
        assert_eq!(call_before("f(a = 1, b = g(2), "), Some(("f".into(), vec!["a".into(), "b".into()], "".into())));
        assert_eq!(call_before("f(a + "), None);
        assert_eq!(call_before("x <- 1"), None);
    }

    #[test]
    fn the_name_a_click_lands_on() {
        let t = "x <- app$ui_app(\"app\", request)";
        assert_eq!(name_at(t, t.find("ui_app").unwrap() + 2).as_deref(), Some("app$ui_app"));
        assert_eq!(name_at(t, t.find("app$").unwrap() + 1).as_deref(), Some("app$ui_app"));
        assert_eq!(name_at("shiny::tags$div", 3).as_deref(), Some("shiny::tags$div"));
        assert_eq!(arg_index("f(a, g(1, 2), "), 2);
    }
}
