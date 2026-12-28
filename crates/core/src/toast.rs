//! What a notification says and shows, taken from its original text (XML).

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// How clicking a toast action activates the sender app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activation {
    #[default]
    Foreground,
    Background,
    Protocol,
    System,
}

/// An interactive button declared inside `<actions>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub content: String,
    pub arguments: String,
    pub activation: Activation,
    pub input_id: Option<String>,
}

/// An inline text reply field declared inside `<actions>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub id: String,
    pub placeholder: String,
    pub title: String,
}

/// Structured `<actions>` metadata parsed from a toast XML payload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    pub inputs: Vec<Input>,
    pub buttons: Vec<Action>,
}

/// Parse `<input>` and `<action>` elements inside `<actions>` after `</visual>`.
pub fn actions(xml: &str) -> Actions {
    let mut out = Actions::default();
    let after_visual = match xml.find("</visual") {
        Some(i) => &xml[i + 8..],
        None => xml,
    };
    let Some(body) = actions_body(after_visual) else { return out };

    let mut rest = body;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(end) = end_of_tag(rest) else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];

        if let Some(attrs) = tag_attrs(tag, "input") {
            let kind = attr(attrs, "type");
            if kind.as_deref().is_some_and(|k| !k.eq_ignore_ascii_case("text")) {
                continue;
            }
            let Some(id) = attr(attrs, "id").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else { continue };
            let placeholder = attr(attrs, "placeHolderContent").or_else(|| attr(attrs, "placeholderContent")).unwrap_or_default().trim().to_string();
            let title = attr(attrs, "title").unwrap_or_default().trim().to_string();
            out.inputs.push(Input { id, placeholder, title });
        } else if let Some(attrs) = tag_attrs(tag, "action") {
            if attr(attrs, "placement").is_some_and(|p| p.eq_ignore_ascii_case("contextMenu")) {
                continue;
            }
            let content = attr(attrs, "content").unwrap_or_default().trim().to_string();
            let arguments = attr(attrs, "arguments").unwrap_or_default();
            let activation = match attr(attrs, "activationType").as_deref() {
                Some(s) if s.eq_ignore_ascii_case("background") => Activation::Background,
                Some(s) if s.eq_ignore_ascii_case("protocol") => Activation::Protocol,
                Some(s) if s.eq_ignore_ascii_case("system") => Activation::System,
                _ => Activation::Foreground,
            };
            let input_id = attr(attrs, "hint-inputId").map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            if content.is_empty() && input_id.is_none() {
                continue;
            }
            out.buttons.push(Action { content, arguments, activation, input_id });
        }
    }
    out
}

/// Find the inner slice of `<actions ...>...</actions>`.
fn actions_body(s: &str) -> Option<&str> {
    let mut rest = s;
    while let Some(i) = rest.find("<actions") {
        rest = &rest[i + 8..];
        let end = end_of_tag(rest)?;
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if !tag.is_empty() && !tag.starts_with(char::is_whitespace) && tag != "/" {
            continue;
        }
        if tag.trim_end().ends_with('/') {
            return None;
        }
        let close = after.find("</actions").unwrap_or(after.len());
        return Some(&after[..close]);
    }
    None
}

/// If `tag` starts with `name` followed by whitespace or `/`, return the attribute slice.
fn tag_attrs<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = tag.strip_prefix(name)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('/') {
        Some(rest.trim_end_matches('/'))
    } else {
        None
    }
}

/// Blocked URI schemes that can launch local executables, scripts, or known Windows handler exploits.
const BLOCKED_PROTOCOL_SCHEMES: &[&str] = &["file", "javascript", "vbscript", "ms-msdt", "search-ms", "ms-officecmd", "cmd", "shell"];

/// Validate a protocol toast URI before passing it to `ShellExecuteW`.
/// Requires an RFC 3986 scheme of at least 2 characters (blocking drive paths like `C:\...`),
/// rejects risky local/script Windows handlers and control characters, and requires a non-empty scheme-specific part.
pub fn valid_protocol_uri(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if s.is_empty() || s.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let colon = s.find(':')?;
    let (scheme, rest) = (&s[..colon], &s[colon + 1..]);
    if scheme.len() < 2 || rest.is_empty() || BLOCKED_PROTOCOL_SCHEMES.iter().any(|b| scheme.eq_ignore_ascii_case(b)) {
        return None;
    }
    let mut bytes = scheme.bytes();
    if !bytes.next()?.is_ascii_alphabetic() || !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        return None;
    }
    Some(s)
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..rest.find('>')?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
    #[test]
    fn parses_actions_and_inputs_without_leaking_into_lines() {
        let xml = r#"<toast launch="conv=42"><visual><binding template="ToastGeneric">
            <text>Alex</text><text>Are we on for lunch?</text>
            </binding></visual>
            <actions>
                <input id="replyBox" type="text" placeHolderContent="Type a reply &amp; send" title="Reply"/>
                <input id="pick" type="selection"/>
                <action content="Send" arguments="action=reply&amp;id=42" activationType="background" hint-inputId="replyBox"/>
                <action content="Open chat" arguments="msteams://chat/42" activationType="protocol"/>
                <action content="Mark as read" arguments="action=read&amp;id=42"/>
                <action content="Dismiss" arguments="dismiss" activationType="system"/>
                <action content="Mute" arguments="mute" placement="contextMenu"/>
            </actions></toast>"#;
        assert_eq!(lines(xml), ["Alex", "Are we on for lunch?"]);
        let parsed = actions(xml);
        assert_eq!(parsed.inputs, vec![Input { id: "replyBox".into(), placeholder: "Type a reply & send".into(), title: "Reply".into() }]);
        assert_eq!(
            parsed.buttons,
            vec![
                Action { content: "Send".into(), arguments: "action=reply&id=42".into(), activation: Activation::Background, input_id: Some("replyBox".into()) },
                Action { content: "Open chat".into(), arguments: "msteams://chat/42".into(), activation: Activation::Protocol, input_id: None },
                Action { content: "Mark as read".into(), arguments: "action=read&id=42".into(), activation: Activation::Foreground, input_id: None },
                Action { content: "Dismiss".into(), arguments: "dismiss".into(), activation: Activation::System, input_id: None },
            ]
        );
    }
    #[test]
    fn actions_handles_malformed_xml_and_icon_only_reply_button() {
        let icon_only = r#"<toast><visual><binding><text>Hi</text></binding></visual><actions><input id="tb"/><action content="" arguments="send" hint-inputId="tb" activationType="Background"/></actions></toast>"#;
        let parsed = actions(icon_only);
        assert_eq!(parsed.inputs.len(), 1);
        assert_eq!(parsed.buttons.len(), 1);
        assert_eq!(parsed.buttons[0].input_id.as_deref(), Some("tb"));
        assert_eq!(parsed.buttons[0].activation, Activation::Background);

        for bad in [
            "",
            "<toast><visual/></toast>",
            "<actions/>",
            "<actions><action",
            "<actions><input id=\"\" type=\"text\"/><action content=\"\"/></actions>",
            "<actionss><action content=\"No\" arguments=\"x\"/></actionss>",
            "<visual><action content=\"Inside visual\" arguments=\"x\"/></visual>",
            "<actions><action content=\"Unclosed\" arguments=\"ą",
        ] {
            assert_eq!(actions(bad), Actions::default(), "{bad}");
        }
    }
    #[test]
    fn validates_protocol_uris() {
        assert_eq!(valid_protocol_uri("https://example.com/a?b=1"), Some("https://example.com/a?b=1"));
        assert_eq!(valid_protocol_uri("  ms-settings:notifications  "), Some("ms-settings:notifications"));
        assert_eq!(valid_protocol_uri("msteams://chat/123"), Some("msteams://chat/123"));
        for bad in [
            "",
            "   ",
            "no-scheme",
            "C:\\Windows\\notepad.exe",
            "file:///C:/a.txt",
            "FILE:///C:/a.txt",
            "javascript:alert(1)",
            "JavaScript:void(0)",
            "vbscript:msgbox(1)",
            "ms-msdt:/id PCWDiagnostic",
            "MS-MSDT:/id PCWDiagnostic",
            "search-ms:query=secret",
            "ms-officecmd:%7B%7D",
            "cmd:/c calc.exe",
            "shell:AppsFolder",
            "https:",
            "1bad://host",
            "http://a\nb",
            "://missing",
        ] {
            assert_eq!(valid_protocol_uri(bad), None, "{bad}");
        }
    }
}
