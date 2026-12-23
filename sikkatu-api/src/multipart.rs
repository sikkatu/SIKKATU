// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one file of a form (`multipart/form-data`): that is how a client that cannot send bare
//! bytes sends a file, the tools of Operit among them (PR 6.7).

/// A file of a form.
#[derive(Debug, PartialEq, Eq)]
pub struct Sent<'a> {
    /// The name the client gave it.
    pub name: String,
    pub bytes: &'a [u8],
}

/// Whether a request with this `Content-Type` carries a form.
pub fn is_form(content_type: &str) -> bool {
    let kind = content_type.split(';').next().unwrap_or("").trim();
    kind.eq_ignore_ascii_case("multipart/form-data")
}

/// The line that parts the fields of a form, by its `Content-Type`.
fn boundary(content_type: &str) -> Option<&str> {
    let value = content_type.split(';').skip(1).find_map(|p| {
        let (name, value) = p.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("boundary")
            .then_some(value.trim())
    })?;
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    (1..=70).contains(&value.len()).then_some(value)
}

/// Where `line` with a line break before it begins in `bytes`.
fn find(bytes: &[u8], line: &[u8]) -> Option<usize> {
    let mut from = 0;
    loop {
        let at = from + bytes[from..].iter().position(|b| *b == b'\r')?;
        if bytes[at + 1..]
            .strip_prefix(b"\n")
            .is_some_and(|r| r.starts_with(line))
        {
            return Some(at);
        }
        from = at + 1;
    }
}

/// The name of the file a field holds, by the headers of the field; none for a field that is
/// no file.
fn file_name(headers: &str) -> Option<String> {
    let line = headers.split("\r\n").find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-disposition")
            .then_some(value)
    })?;
    // `name="..."` ends in the same letters: the parameter begins after a mark.
    let at = line
        .match_indices("filename=\"")
        .map(|(i, _)| i)
        .find(|i| line[..*i].ends_with([' ', ';']))?;
    let name = line[at + "filename=\"".len()..].split('"').next()?;
    // A quote inside the name is sent as `%22`, as a page of a browser sends it.
    Some(name.replace("%22", "\""))
}

/// The file of the form `body`; none when it is not such a form, or does not hold exactly one
/// file. Fields that are no files are passed over.
pub fn file_of<'a>(content_type: &str, body: &'a [u8]) -> Option<Sent<'a>> {
    let line = format!("--{}", boundary(content_type)?);
    let line = line.as_bytes();
    // What stands before the first line is no part of the form.
    let mut rest = match body.strip_prefix(line) {
        Some(r) => r,
        None => &body[find(body, line)? + 2 + line.len()..],
    };
    let mut file = None;
    while !rest.starts_with(b"--") {
        let end = rest.iter().position(|b| *b == b'\n')?;
        if !rest[..end].iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        rest = &rest[end + 1..];
        // A field without headers begins with its empty line.
        let (headers, content) = match rest.strip_prefix(b"\r\n") {
            Some(c) => (&rest[..0], c),
            None => {
                let at = rest.windows(4).position(|w| w == b"\r\n\r\n")?;
                (&rest[..at], &rest[at + 4..])
            }
        };
        // The line break before the next line belongs to it, not to the field: an empty
        // field has nothing but that break.
        let end = find(content, line)?;
        let headers = std::str::from_utf8(headers).ok()?;
        if let Some(name) = file_name(headers) {
            let bytes = &content[..end];
            if file.replace(Sent { name, bytes }).is_some() {
                return None;
            }
        }
        rest = &content[end + 2 + line.len()..];
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIND: &str = "multipart/form-data; boundary=xYz";

    fn name_of(content_type: &str, body: &str) -> Option<(String, String)> {
        let body = body.replace('|', "\r\n");
        file_of(content_type, body.as_bytes())
            .map(|s| (s.name, String::from_utf8(s.bytes.to_vec()).unwrap()))
    }

    fn sent(name: &str, bytes: &str) -> Option<(String, String)> {
        Some((name.into(), bytes.replace('|', "\r\n")))
    }

    #[test]
    fn the_one_file_of_a_form() {
        // As OkHttp writes it, with a field before the file and one after.
        let form = "--xYz|Content-Disposition: form-data; name=\"note\"|Content-Length: 5||words\
                    |--xYz|Content-Disposition: form-data; name=\"file\"; filename=\"a %22b%22.dxf\"\
                    |Content-Type: application/octet-stream|Content-Length: 12||0|--xY|--xYy|EOF\
                    |--xYz|Content-Disposition: form-data; name=\"filename=\"||x|--xYz--|";
        assert_eq!(name_of(KIND, form), sent("a \"b\".dxf", "0|--xY|--xYy|EOF"));
        for kind in [
            "multipart/form-data; boundary=\"xYz\"",
            "Multipart/Form-Data; charset=utf-8; Boundary=xYz",
        ] {
            assert!(is_form(kind));
            assert!(name_of(kind, form).is_some(), "{kind}");
        }
        // Something before the first line, blanks after a line, headers in small letters.
        let form =
            "before|--xYz  |content-disposition: form-data; filename=\"\u{43f}.pdf\"; name=\"f\"\
                    ||%PDF|--xYz--";
        assert_eq!(name_of(KIND, form), sent("\u{43f}.pdf", "%PDF"));
        let empty = "--xYz|Content-Disposition: form-data; name=\"f\"; filename=\"e\"|||--xYz--|";
        assert_eq!(name_of(KIND, empty), sent("e", ""));
        let bare =
            "--xYz||no headers|--xYz|Content-Disposition: form-data; filename=\"e\"||1|--xYz--";
        assert_eq!(name_of(KIND, bare), sent("e", "1"));
    }

    #[test]
    fn what_is_no_form_with_one_file_is_none() {
        let part = "--xYz|Content-Disposition: form-data; name=\"f\"; filename=\"e\"||1|";
        let two = format!("{part}{part}--xYz--|");
        let field = "--xYz|Content-Disposition: form-data; name=\"f\"||1|--xYz--|";
        for body in [
            two.as_str(),
            field,
            part,
            "--xYz--|",
            "--xYz",
            "",
            "--other|Content-Disposition: form-data; filename=\"e\"||1|--other--",
            "--xYzz|Content-Disposition: form-data; filename=\"e\"||1|--xYz--",
            "--xYz|Content-Disposition: form-data; filename=\"e\"|--xYz--",
        ] {
            assert_eq!(name_of(KIND, body), None, "{body:?}");
        }
        for kind in [
            "multipart/form-data",
            "multipart/form-data; boundary=",
            "multipart/form-data; boundary=\"\"",
        ] {
            assert_eq!(name_of(kind, &format!("{part}--xYz--|")), None, "{kind}");
        }
        assert!(!is_form("application/octet-stream") && !is_form(""));
    }
}
