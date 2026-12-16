//! Minimální čtečka XML (RouteProperties.xml, ScenarioProperties.xml, blueprinty v .xml).
//! Volá stejný `Visitor` jako SERZ parser: open / value (jen u listových prvků) / close.

use crate::serz::Visitor;

/// Převede bajty souboru na text (UTF-8 s/bez BOM, případně UTF-16).
pub fn decode_text(d: &[u8]) -> String {
    if d.starts_with(&[0xFF, 0xFE]) {
        let u: Vec<u16> = d[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    if d.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = d[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    let d = d.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(d);
    String::from_utf8_lossy(d).into_owned()
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(semi) = rest.find(';') else { break };
        let ent = &rest[1..semi];
        let rep = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match rep {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Najde konec tagu `>` (respektuje uvozovky v atributech).
fn tag_end(s: &str, from: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &b) in s.as_bytes()[from..].iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(from + i),
            None => {}
        }
    }
    None
}

pub fn walk<V: Visitor>(s: &str, v: &mut V) {
    let mut i = 0usize;
    let mut leaf_start: Option<usize> = None;
    while let Some(off) = s[i..].find('<') {
        let lt = i + off;
        let rest = &s[lt..];
        if rest.starts_with("<!--") {
            match s[lt..].find("-->") {
                Some(e) => i = lt + e + 3,
                None => return,
            }
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            leaf_start = None;
            match tag_end(s, lt) {
                Some(e) => i = e + 1,
                None => return,
            }
            continue;
        }
        let Some(gt) = tag_end(s, lt) else { return };
        if rest.starts_with("</") {
            let name = s[lt + 2..gt].trim();
            if let Some(st) = leaf_start.take() {
                v.value(name, Some(&unescape(&s[st..lt])));
            }
            v.close(name);
        } else {
            let inner = &s[lt + 1..gt];
            let self_closing = inner.ends_with('/');
            let name_end = inner.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(inner.len());
            let name = &inner[..name_end];
            v.open(name);
            if self_closing {
                v.value(name, Some(""));
                v.close(name);
                leaf_start = None;
            } else {
                leaf_start = Some(gt + 1);
            }
        }
        i = gt + 1;
    }
}
