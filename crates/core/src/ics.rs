//! Reads calendars in iCalendar form and lists what happens between two days.
use crate::date::{Date, DAY};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub title: String,
    pub place: String,
    /// Local seconds.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub uid: String,
    pub source_id: String,
    pub description: String,
    pub meeting_url: Option<String>,
}

#[derive(Clone, Debug)]
struct Stamp {
    /// Wall-clock seconds (or UTC seconds if `utc`, or local midnight if `all_day`).
    wall: i64,
    /// Local seconds after timezone conversion.
    local: i64,
    all_day: bool,
    utc: bool,
    tzid: Option<String>,
}

#[derive(Default, Clone)]
struct Raw {
    title: String,
    place: String,
    description: String,
    url: String,
    conference: String,
    start: Option<Stamp>,
    end: Option<i64>,
    rule: String,
    skip: Vec<i64>,
    recurrence_id: Option<i64>,
    uid: String,
    cancelled: bool,
}

#[derive(Default, Clone, Debug)]
struct TzRule {
    dtstart: Option<i64>,
    offset_from: i64,
    offset_to: i64,
    rrule: String,
    rdates: Vec<i64>,
}

#[derive(Default, Clone, Debug)]
struct VTimezone {
    tzid: String,
    rules: Vec<TzRule>,
}

fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim().to_string()
}

/// Strictly validates that `raw` is a safe `https://` URL (rejecting `http://`, `javascript:`, `file:`, etc.).
pub fn is_safe_https_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() <= 8 || !s.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return false;
    }
    if s.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return false;
    }
    let rest = &s[8..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    !host.is_empty() && host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// Returns `true` if `url` is a verified `https://` URL pointing to a known video conference provider.
pub fn is_meeting_host(url: &str) -> bool {
    if !is_safe_https_url(url) {
        return false;
    }
    let rest = &url.trim()[8..];
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").split(':').next().unwrap_or("").to_ascii_lowercase();
    const HOSTS: &[&str] = &[
        "zoom.us",
        "zoom.com",
        "meet.google.com",
        "teams.microsoft.com",
        "teams.live.com",
        "webex.com",
        "meet.jit.si",
        "whereby.com",
        "gotomeeting.com",
        "bluejeans.com",
        "chime.aws",
        "facetime.apple.com",
        "around.co",
        "gather.town",
        "discord.gg",
    ];
    HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

fn clean_candidate_url(raw: &str) -> String {
    let mut s = raw.trim().replace("&amp;", "&");
    while let Some(last) = s.chars().last() {
        if matches!(last, '>' | ')' | ']' | ',' | '.' | ';' | '"' | '\'' | '\\') {
            s.pop();
        } else {
            break;
        }
    }
    s
}

/// Scans arbitrary text (HTML or plain text) for the first verified `https://` conference URL.
pub fn find_meeting_url_in_text(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find("https://") {
        let start = offset + pos;
        let tail = &text[start..];
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')')).unwrap_or(tail.len());
        let cand = clean_candidate_url(&tail[..end]);
        if is_meeting_host(&cand) {
            return Some(cand);
        }
        offset = start + 8;
    }
    None
}

/// Extracts a verified `https://` conference URL from iCalendar or provider fields.
/// Priority: dedicated conference field -> URL -> LOCATION -> DESCRIPTION.
pub fn extract_meeting_url(conference: &str, url: &str, location: &str, description: &str) -> Option<String> {
    let conf = clean_candidate_url(conference);
    if is_safe_https_url(&conf) {
        return Some(conf);
    }
    let u = clean_candidate_url(url);
    if is_safe_https_url(&u) && (is_meeting_host(&u) || looks_like_conference_url(&u)) {
        return Some(u);
    }
    if let Some(found) = find_meeting_url_in_text(location) {
        return Some(found);
    }
    find_meeting_url_in_text(description)
}

fn looks_like_conference_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["meet", "zoom", "teams", "webex", "jitsi", "whereby", "chime", "bluejeans", "gotomeeting", "call", "video", "join"].iter().any(|k| lower.contains(k))
}

/// Parses an iCalendar UTC offset such as `+0100`, `-0500`, `+0530`, `-043000`.
fn parse_offset(s: &str) -> Option<i64> {
    let s = s.trim();
    let sign = match s.as_bytes().first()? {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return None,
    };
    let h = s.get(1..3)?.parse::<i64>().ok()?;
    let m = s.get(3..5)?.parse::<i64>().ok()?;
    let sec = s.get(5..7).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    if h > 18 || m >= 60 || sec >= 60 {
        return None;
    }
    Some(sign * (h * 3600 + m * 60 + sec))
}

/// Extracts `TZID=...` from a property head like `DTSTART;TZID="America/New_York"`.
fn parse_tzid(head: &str) -> Option<String> {
    for param in head.split(';').skip(1) {
        if let Some((k, v)) = param.split_once('=') {
            if k.trim().eq_ignore_ascii_case("TZID") {
                let tz = v.trim().trim_matches('"').trim();
                if !tz.is_empty() {
                    return Some(tz.to_string());
                }
            }
        }
    }
    None
}

/// Parses wall-clock date/time without applying timezone conversion.
/// Returns `(seconds, all_day, is_utc)`.
fn parse_raw_stamp(v: &str) -> Option<(i64, bool, bool)> {
    let v = v.trim();
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let d = Date::new(n(0, 4)? as i32, n(4, 6)? as u8, n(6, 8)? as u8);
    if !(1..=12).contains(&d.m) || d.d == 0 || d.d > d.month_len() {
        return None;
    }
    if v.len() < 15 {
        return Some((d.days() * DAY, true, false));
    }
    let h = n(9, 11)?;
    let m = n(11, 13)?;
    let s = n(13, 15)?;
    if h >= 24 || m >= 60 || s >= 60 {
        return None;
    }
    let t = d.days() * DAY + h * 3600 + m * 60 + s;
    Some((t, false, v.ends_with('Z') || v.ends_with('z')))
}

/// Computes the date of the `nth` weekday (`0 = Mon .. 6 = Sun`, `nth > 0` from start, `nth < 0` from end) in `year`/`month`.
fn nth_weekday(year: i32, month: u8, weekday: usize, nth: i64) -> Option<Date> {
    let first = Date::new(year, month, 1);
    let len = first.month_len() as i64;
    let w0 = first.weekday();
    if nth > 0 {
        let delta = (weekday as i64 - w0 as i64).rem_euclid(7);
        let day = 1 + delta + (nth - 1) * 7;
        (day <= len).then(|| Date::new(year, month, day as u8))
    } else if nth < 0 {
        let last_w = (w0 + (len - 1) as usize) % 7;
        let delta = (last_w as i64 - weekday as i64).rem_euclid(7);
        let day = len - delta + (nth + 1) * 7;
        (day >= 1).then(|| Date::new(year, month, day as u8))
    } else {
        None
    }
}

/// Evaluates a `VTIMEZONE` `RRULE` (typically `FREQ=YEARLY;BYMONTH=M;BYDAY=nWW`) for a specific `year`.
fn tz_rule_transition(rule: &TzRule, year: i32) -> Option<i64> {
    let dtstart = rule.dtstart?;
    let tod = dtstart.rem_euclid(DAY);
    let get = |k: &str| rule.rrule.split(';').find_map(|p| p.split_once('=').filter(|x| x.0.eq_ignore_ascii_case(k)).map(|x| x.1));
    if !get("FREQ").is_some_and(|f| f.eq_ignore_ascii_case("YEARLY")) {
        return None;
    }
    let month = get("BYMONTH").and_then(|v| v.parse::<u8>().ok()).unwrap_or_else(|| Date::of(dtstart).m);
    if !(1..=12).contains(&month) {
        return None;
    }
    let date = if let Some(byday) = get("BYDAY") {
        let part = byday.split(',').next()?;
        let (n_str, wd_str) = part.split_at_checked(part.len().checked_sub(2)?)?;
        let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
        let wd = names.iter().position(|m| m.eq_ignore_ascii_case(wd_str))?;
        let nth = n_str.parse::<i64>().unwrap_or(1);
        nth_weekday(year, month, wd, nth)?
    } else {
        let base_d = Date::of(dtstart).d;
        let d = Date::new(year, month, 1);
        Date::new(year, month, base_d.min(d.month_len()))
    };
    let ts = date.days() * DAY + tod;
    if ts < dtstart {
        return None;
    }
    if let Some(until_s) = get("UNTIL") {
        if let Some((u, all_day, is_utc)) = parse_raw_stamp(until_s) {
            let u_wall = if is_utc {
                u + rule.offset_from
            } else if all_day {
                u + DAY - 1
            } else {
                u
            };
            if ts > u_wall {
                return None;
            }
        }
    }
    Some(ts)
}

fn resolve_vtimezone(tz: &VTimezone, wall: i64) -> Option<i64> {
    if tz.rules.is_empty() {
        return None;
    }
    let year = Date::of(wall).y;
    let mut best: Option<(i64, i64)> = None;
    let mut earliest: Option<(i64, i64)> = None;
    for rule in &tz.rules {
        if let Some(dt) = rule.dtstart {
            if earliest.is_none_or(|(e, _)| dt < e) {
                earliest = Some((dt, rule.offset_from));
            }
            if dt <= wall && best.is_none_or(|(b, _)| dt > b) {
                best = Some((dt, rule.offset_to));
            }
        }
        for &rd in &rule.rdates {
            if rd <= wall && best.is_none_or(|(b, _)| rd > b) {
                best = Some((rd, rule.offset_to));
            }
        }
        if !rule.rrule.is_empty() {
            for y in [year - 1, year, year + 1] {
                if let Some(ts) = tz_rule_transition(rule, y) {
                    if ts <= wall && best.is_none_or(|(b, _)| ts > b) {
                        best = Some((ts, rule.offset_to));
                    }
                }
            }
        }
    }
    best.or(earliest).map(|(_, off)| off)
}

/// Built-in fallback for common IANA and Windows timezone identifiers when no `VTIMEZONE` block is embedded.
fn builtin_tz_offset(tzid: &str, wall: i64) -> Option<i64> {
    let key = tzid.trim().trim_matches('"').to_ascii_lowercase();
    let us_dst = |std_h: i64| -> i64 {
        let y = Date::of(wall).y;
        let start = nth_weekday(y, 3, 6, 2).map_or(i64::MAX, |d| d.days() * DAY + 2 * 3600);
        let end = nth_weekday(y, 11, 6, 1).map_or(i64::MIN, |d| d.days() * DAY + 2 * 3600);
        if wall >= start && wall < end {
            (std_h + 1) * 3600
        } else {
            std_h * 3600
        }
    };
    let eu_dst = |std_h: i64| -> i64 {
        let y = Date::of(wall).y;
        // EU transitions at 01:00 UTC -> (1 + std_h) local in spring, (2 + std_h) local in autumn.
        let start = nth_weekday(y, 3, 6, -1).map_or(i64::MAX, |d| d.days() * DAY + (1 + std_h) * 3600);
        let end = nth_weekday(y, 10, 6, -1).map_or(i64::MIN, |d| d.days() * DAY + (2 + std_h) * 3600);
        if wall >= start && wall < end {
            (std_h + 1) * 3600
        } else {
            std_h * 3600
        }
    };
    let au_dst = |std_h: i64| -> i64 {
        let y = Date::of(wall).y;
        let end_dst = nth_weekday(y, 4, 6, 1).map_or(i64::MIN, |d| d.days() * DAY + 3 * 3600);
        let start_dst = nth_weekday(y, 10, 6, 1).map_or(i64::MAX, |d| d.days() * DAY + 2 * 3600);
        if wall < end_dst || wall >= start_dst {
            (std_h + 1) * 3600
        } else {
            std_h * 3600
        }
    };
    match key.as_str() {
        "utc" | "gmt" | "etc/utc" | "etc/gmt" | "z" => Some(0),
        "america/new_york" | "us/eastern" | "eastern standard time" | "america/toronto" => Some(us_dst(-5)),
        "america/chicago" | "us/central" | "central standard time" => Some(us_dst(-6)),
        "america/denver" | "us/mountain" | "mountain standard time" => Some(us_dst(-7)),
        "america/los_angeles" | "us/pacific" | "pacific standard time" | "america/vancouver" => Some(us_dst(-8)),
        "america/anchorage" | "us/alaska" | "alaskan standard time" => Some(us_dst(-9)),
        "america/phoenix" | "us/arizona" | "us mountain standard time" => Some(-7 * 3600),
        "pacific/honolulu" | "us/hawaii" | "hawaiian standard time" => Some(-10 * 3600),
        "europe/london" | "gmt standard time" | "europe/dublin" | "europe/lisbon" => Some(eu_dst(0)),
        "europe/warsaw"
        | "europe/berlin"
        | "europe/paris"
        | "europe/madrid"
        | "europe/rome"
        | "europe/amsterdam"
        | "europe/brussels"
        | "europe/prague"
        | "europe/vienna"
        | "europe/zurich"
        | "europe/stockholm"
        | "europe/oslo"
        | "central european standard time"
        | "w. europe standard time"
        | "romance standard time" => Some(eu_dst(1)),
        "europe/athens" | "europe/helsinki" | "europe/bucharest" | "europe/kyiv" | "europe/kiev" | "fle standard time" | "gtb standard time" => Some(eu_dst(2)),
        "asia/dubai" | "arabian standard time" => Some(4 * 3600),
        "asia/kolkata" | "asia/calcutta" | "india standard time" => Some(5 * 3600 + 1800),
        "asia/singapore" | "asia/shanghai" | "asia/hong_kong" | "asia/taipei" | "china standard time" | "singapore standard time" => Some(8 * 3600),
        "asia/tokyo" | "tokyo standard time" | "asia/seoul" | "korea standard time" => Some(9 * 3600),
        "australia/sydney" | "australia/melbourne" | "aus eastern standard time" => Some(au_dst(10)),
        _ => {
            // Support Etc/GMT+N / Etc/GMT-N (IANA sign convention: Etc/GMT+5 == UTC-5) and UTC+N / UTC-N.
            if let Some(rest) = key.strip_prefix("etc/gmt") {
                return rest.parse::<i64>().ok().filter(|h| (-14..=14).contains(h)).map(|h| -h * 3600);
            }
            if let Some(rest) = key.strip_prefix("utc") {
                if let Some(off) = parse_offset(rest) {
                    return Some(off);
                }
                return rest.parse::<i64>().ok().filter(|h| (-14..=14).contains(h)).map(|h| h * 3600);
            }
            None
        }
    }
}

fn resolve_tz_offset(tzid: &str, wall: i64, zones: &[VTimezone]) -> Option<i64> {
    if let Some(tz) = zones.iter().find(|z| z.tzid.eq_ignore_ascii_case(tzid)) {
        if let Some(off) = resolve_vtimezone(tz, wall) {
            return Some(off);
        }
    }
    builtin_tz_offset(tzid, wall)
}

fn wall_to_local(wall: i64, all_day: bool, utc: bool, tzid: Option<&str>, zones: &[VTimezone], to_local: &dyn Fn(i64) -> i64) -> i64 {
    if all_day {
        wall
    } else if utc {
        to_local(wall)
    } else if let Some(tz) = tzid {
        if let Some(off) = resolve_tz_offset(tz, wall, zones) {
            to_local(wall - off)
        } else {
            wall
        }
    } else {
        wall
    }
}

/// `20261224T150000Z`, `20261224T150000`, `20261224` with optional `TZID`.
fn stamp(v: &str, tzid: Option<String>, zones: &[VTimezone], to_local: &dyn Fn(i64) -> i64) -> Option<Stamp> {
    let (wall, all_day, utc) = parse_raw_stamp(v)?;
    let local = wall_to_local(wall, all_day, utc, tzid.as_deref(), zones, to_local);
    Some(Stamp { wall, local, all_day, utc, tzid })
}

/// Everything touching `from..to` (days, `to` excluded). `to_local` turns UTC seconds into local ones.
pub fn events(text: &str, from: Date, to: Date, to_local: &dyn Fn(i64) -> i64) -> Vec<Event> {
    let unfolded = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");

    // Pass 1: collect VTIMEZONE definitions (they may appear anywhere in the VCALENDAR).
    let mut zones: Vec<VTimezone> = Vec::new();
    let mut cur_tz: Option<VTimezone> = None;
    let mut cur_rule: Option<TzRule> = None;
    for line in unfolded.lines() {
        let Some((head, val)) = line.split_once(':') else { continue };
        let name = head.split(';').next().unwrap_or("").trim().to_ascii_uppercase();
        let val_trim = val.trim();
        match (name.as_str(), val_trim) {
            ("BEGIN", "VTIMEZONE") => {
                cur_tz = Some(VTimezone::default());
                cur_rule = None;
            }
            ("END", "VTIMEZONE") => {
                cur_rule = None;
                if let Some(tz) = cur_tz.take() {
                    if !tz.tzid.is_empty() {
                        zones.push(tz);
                    }
                }
            }
            ("BEGIN", "STANDARD" | "DAYLIGHT") if cur_tz.is_some() => {
                cur_rule = Some(TzRule::default());
            }
            ("END", "STANDARD" | "DAYLIGHT") if cur_tz.is_some() => {
                if let (Some(tz), Some(rule)) = (cur_tz.as_mut(), cur_rule.take()) {
                    tz.rules.push(rule);
                }
            }
            _ => {
                if let Some(rule) = cur_rule.as_mut() {
                    match name.as_str() {
                        "DTSTART" => rule.dtstart = parse_raw_stamp(val_trim).map(|s| s.0),
                        "TZOFFSETFROM" => {
                            if let Some(off) = parse_offset(val_trim) {
                                rule.offset_from = off;
                            }
                        }
                        "TZOFFSETTO" => {
                            if let Some(off) = parse_offset(val_trim) {
                                rule.offset_to = off;
                            }
                        }
                        "RRULE" => rule.rrule = val_trim.to_string(),
                        "RDATE" => {
                            rule.rdates.extend(val_trim.split(',').filter_map(parse_raw_stamp).map(|s| s.0));
                        }
                        _ => {}
                    }
                } else if let Some(tz) = cur_tz.as_mut() {
                    if name == "TZID" {
                        tz.tzid = val_trim.trim_matches('"').to_string();
                    }
                }
            }
        }
    }

    // Pass 2: collect VEVENT blocks using parsed VTIMEZONEs.
    let mut raws: Vec<Raw> = Vec::new();
    let mut cur: Option<Raw> = None;
    let mut nested = 0;
    for line in unfolded.lines() {
        let Some((head, val)) = line.split_once(':') else { continue };
        let name = head.split(';').next().unwrap_or("").trim().to_ascii_uppercase();
        match (name.as_str(), val.trim()) {
            ("BEGIN", "VEVENT") => cur = Some(Raw::default()),
            ("END", "VEVENT") => raws.extend(cur.take()),
            ("BEGIN", _) if cur.is_some() => nested += 1,
            ("END", _) if cur.is_some() => nested -= 1,
            _ => {}
        }
        let Some(r) = cur.as_mut().filter(|_| nested == 0) else { continue };
        let tzid = parse_tzid(head);
        match name.as_str() {
            "SUMMARY" => r.title = unescape(val),
            "LOCATION" => r.place = unescape(val),
            "DESCRIPTION" => r.description = unescape(val),
            "URL" => r.url = unescape(val),
            "X-GOOGLE-CONFERENCE" => r.conference = unescape(val),
            "DTSTART" => r.start = stamp(val, tzid, &zones, to_local),
            "DTEND" => r.end = stamp(val, tzid, &zones, to_local).map(|s| s.local),
            "RRULE" => r.rule = val.trim().to_string(),
            "EXDATE" => r.skip.extend(val.split(',').filter_map(|v| stamp(v, tzid.clone(), &zones, to_local)).map(|s| s.local)),
            "RECURRENCE-ID" => r.recurrence_id = stamp(val, tzid, &zones, to_local).map(|s| s.local),
            "UID" => r.uid = val.trim().to_string(),
            "STATUS" => r.cancelled = val.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    let moved: Vec<(String, i64)> = raws.iter().filter_map(|r| r.recurrence_id.map(|t| (r.uid.clone(), t))).collect();
    let (lo, hi) = (from.days() * DAY, to.days() * DAY);
    let mut out = Vec::new();
    for r in &raws {
        let Some(st) = r.start.as_ref() else { continue };
        if r.cancelled {
            continue;
        }
        let len = (r.end.unwrap_or(st.local + if st.all_day { DAY } else { 0 }) - st.local).max(0);
        let meeting_url = extract_meeting_url(&r.conference, &r.url, &r.place, &r.description);
        let mut push_local = |s: i64| {
            let gone = r.skip.contains(&s) || r.recurrence_id.is_none() && moved.iter().any(|m| m.0 == r.uid && m.1 == s);
            if !gone && s < hi && (s + len > lo || s >= lo) {
                out.push(Event {
                    title: r.title.clone(),
                    place: r.place.clone(),
                    start: s,
                    end: s + len,
                    all_day: st.all_day,
                    uid: r.uid.clone(),
                    source_id: String::new(),
                    description: r.description.clone(),
                    meeting_url: meeting_url.clone(),
                });
            }
        };
        if r.rule.is_empty() || r.recurrence_id.is_some() {
            push_local(st.local);
        } else {
            // Expand in wall-clock time, then convert each occurrence through TZID -> UTC -> local
            // so DST transitions in either the source timezone or local timezone stay accurate.
            let tz_ref = st.tzid.as_deref();
            let mut push_wall = |w: i64| {
                let s = wall_to_local(w, st.all_day, st.utc, tz_ref, &zones, to_local);
                push_local(s);
            };
            // Pad lo/hi by ±1 day in wall-clock space to safely cover timezone offset differences.
            repeat(&r.rule, st, lo - len - DAY, hi + DAY, &zones, to_local, &mut push_wall);
        }
    }
    out.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    out
}

fn repeat(rule: &str, st: &Stamp, lo: i64, hi: i64, zones: &[VTimezone], to_local: &dyn Fn(i64) -> i64, push: &mut dyn FnMut(i64)) {
    let start = st.wall;
    let get = |k: &str| rule.split(';').find_map(|p| p.split_once('=').filter(|x| x.0 == k).map(|x| x.1));
    let step = get("INTERVAL").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let mut left = get("COUNT").and_then(|v| v.parse::<i64>().ok()).unwrap_or(i64::MAX);
    let until = get("UNTIL")
        .and_then(|v| {
            let (w, day, utc) = parse_raw_stamp(v)?;
            if day {
                Some(w + DAY - 1)
            } else if utc {
                // Convert UTC UNTIL to the event's wall-clock space if TZID is present, or local if floating.
                if st.utc {
                    Some(w)
                } else if let Some(tz) = st.tzid.as_deref() {
                    let off = resolve_tz_offset(tz, w, zones).unwrap_or(0);
                    Some(w + off)
                } else {
                    Some(to_local(w))
                }
            } else {
                Some(w)
            }
        })
        .unwrap_or(i64::MAX);
    let (d0, tod) = (Date::of(start), start.rem_euclid(DAY));
    let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let by: Vec<(i64, usize)> = get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|x| {
                    let (n, d) = x.split_at_checked(x.len().checked_sub(2)?)?;
                    Some((n.parse().unwrap_or(0), names.iter().position(|m| *m == d)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let places: Vec<i64> = get("BYSETPOS").map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let freq = get("FREQ").unwrap_or("");
    let mut emit = |d: Date| -> bool {
        let t = d.days() * DAY + tod;
        if t < start {
            return true;
        }
        if t > until || t >= hi || left <= 0 {
            return false;
        }
        left -= 1;
        if t >= lo {
            push(t);
        }
        true
    };
    // Bounded: 200 years of daily events.
    for i in 0..73_000i64 {
        let k = i * step;
        let go = match freq {
            "DAILY" => emit(d0.add(k)),
            "WEEKLY" if by.is_empty() => emit(d0.add(7 * k)),
            "WEEKLY" => {
                let mon = d0.week_start(true).add(7 * k);
                let mut days: Vec<usize> = by.iter().map(|b| b.1).collect();
                days.sort();
                days.into_iter().all(|w| emit(mon.add(w as i64)))
            }
            "MONTHLY" => {
                let first = Date { d: 1, ..d0 }.add_months(k as i32);
                if by.is_empty() {
                    let d = Date { d: d0.d, ..first };
                    if d.d <= first.month_len() {
                        emit(d)
                    } else {
                        first.days() * DAY < hi
                    }
                } else {
                    let len = first.month_len() as i64;
                    let weekday = first.weekday();
                    // Visit each matching date once, in order, before applying COUNT and UNTIL.
                    let days: Vec<i64> = (0..len)
                        .filter(|&day| {
                            let w = (weekday + day as usize) % 7;
                            let nth = day / 7 + 1;
                            let from_end = -((len - 1 - day) / 7 + 1);
                            by.iter().any(|&(n, weekday)| w == weekday && (n == 0 || n == nth || n == from_end))
                        })
                        .collect();
                    // "The second Tuesday" is `BYDAY=TU;BYSETPOS=2` in some programs, "the last working day" in all of them.
                    let n = days.len() as i64;
                    days.iter().zip(1..).all(|(&day, i)| if places.is_empty() || places.contains(&i) || places.contains(&(i - n - 1)) { emit(first.add(day)) } else { true })
                }
            }
            "YEARLY" => {
                let d = Date { y: d0.y + k as i32, ..d0 };
                if d.d <= d.month_len() {
                    emit(d)
                } else {
                    true
                }
            }
            _ => {
                emit(d0);
                false
            }
        };
        if !go {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(body: &str, from: Date, days: i64) -> Vec<(String, String)> {
        let t = format!("BEGIN:VCALENDAR\r\n{}\r\nEND:VCALENDAR", body.replace('\n', "\r\n"));
        events(&t, from, from.add(days), &|u| u + 3600).into_iter().map(|e| (e.title, format!("{} {}", Date::of(e.start).key(), crate::date::clock(crate::date::minutes(e.start), true)))).collect()
    }
    #[test]
    fn single_folded_and_utc() {
        let r = list("BEGIN:VEVENT\nSUMMARY:Design\\, rev\n iew\nDTSTART:20261224T130000Z\nDTEND:20261224T140000Z\nBEGIN:VALARM\nSUMMARY:no\nEND:VALARM\nEND:VEVENT", Date::new(2026, 12, 24), 1);
        assert_eq!(r, [("Design, review".to_string(), "2026-12-24 14:00".to_string())]);
    }
    #[test]
    fn weekly_with_exceptions_and_moves() {
        let r = list(
            "BEGIN:VEVENT\nUID:a\nSUMMARY:Standup\nDTSTART;TZID=Europe/Warsaw:20261130T093000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\nEXDATE;TZID=Europe/Warsaw:20261225T093000\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261223T093000\nSUMMARY:Standup late\nDTSTART:20261223T110000\nEND:VEVENT",
            Date::new(2026, 12, 21),
            7,
        );
        assert_eq!(r.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["2026-12-21 9:30", "2026-12-23 11:00"]);
    }
    #[test]
    fn rules() {
        let one =
            |rule: &str, start: &str, from: Date, days| list(&format!("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:{start}\nRRULE:{rule}\nEND:VEVENT"), from, days).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(one("FREQ=DAILY;COUNT=3", "20261224T100000", Date::new(2026, 12, 20), 30).len(), 3);
        assert_eq!(one("FREQ=DAILY;INTERVAL=2;UNTIL=20261230", "20261224T100000", Date::new(2026, 12, 20), 30).len(), 4);
        assert_eq!(one("FREQ=MONTHLY;BYDAY=-1FR", "20261127T100000", Date::new(2026, 12, 1), 31), ["2026-12-25 10:00"]);
        assert_eq!(one("FREQ=MONTHLY;BYDAY=2TU", "20261110T100000", Date::new(2026, 12, 1), 31), ["2026-12-08 10:00"]);
        assert_eq!(one("FREQ=MONTHLY", "20260131T100000", Date::new(2026, 3, 1), 31), ["2026-03-31 10:00"]);
        assert_eq!(one("FREQ=YEARLY", "19900315", Date::new(2027, 3, 1), 31), ["2027-03-15 0:00"]);
        assert_eq!(one("FREQ=SECONDLY", "20261224T100000", Date::new(2026, 12, 24), 1).len(), 1);
    }
    #[test]
    fn monthly_plain_weekdays_include_every_match() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261207T090000\nRRULE:FREQ=MONTHLY;BYDAY=MO;COUNT=5\nEND:VEVENT", Date::new(2026, 12, 1), 50);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-12-07 9:00", "2026-12-14 9:00", "2026-12-21 9:00", "2026-12-28 9:00", "2027-01-04 9:00",]);
    }
    #[test]
    fn monthly_weekdays_are_counted_in_date_order() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261207T090000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR,1MO;COUNT=3\nEND:VEVENT", Date::new(2026, 12, 1), 62);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-12-07 9:00", "2026-12-25 9:00", "2027-01-04 9:00"]);
    }
    #[test]
    fn monthly_overlapping_weekdays_count_once() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20260803T090000\nRRULE:FREQ=MONTHLY;BYDAY=1MO,-5MO;COUNT=3\nEXDATE:20260907T090000\nEND:VEVENT", Date::new(2026, 8, 1), 92);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-08-03 9:00", "2026-10-05 9:00"]);
    }
    #[test]
    fn monthly_weekdays_respect_start_and_until() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261209T090000\nRRULE:FREQ=MONTHLY;BYDAY=WE,MO;UNTIL=20270104T090000\nEND:VEVENT", Date::new(2026, 12, 1), 45);
        assert_eq!(
            r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(),
            ["2026-12-09 9:00", "2026-12-14 9:00", "2026-12-16 9:00", "2026-12-21 9:00", "2026-12-23 9:00", "2026-12-28 9:00", "2026-12-30 9:00", "2027-01-04 9:00",]
        );
    }
    #[test]
    fn monthly_places_among_the_weekdays() {
        let days = |rule: &str| {
            let r = list(&format!("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261201T090000\nRRULE:FREQ=MONTHLY;{rule}\nEND:VEVENT"), Date::new(2026, 12, 1), 62);
            r.into_iter().map(|e| e.1.split(' ').next().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(days("BYDAY=TU;BYSETPOS=2"), ["2026-12-08", "2027-01-12"], "the second Tuesday");
        assert_eq!(days("BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"), ["2026-12-31", "2027-01-29"], "the last working day");
        assert_eq!(days("BYDAY=SA,SU;BYSETPOS=1,-1;COUNT=3"), ["2026-12-05", "2026-12-27", "2027-01-02"]);
    }
    #[test]
    fn garbage_is_harmless() {
        assert!(events("BEGIN:VEVENT\nDTSTART:2026\nDTSTART:ąąąąąąąąąąąą\nRRULE:FREQ=WEEKLY;BYDAY=X\nRRULE:FREQ=WEEKLY;BYDAY=€\nEND:VEVENT", Date::new(2026, 1, 1), Date::new(2026, 2, 1), &|x| x)
            .is_empty());
    }

    #[test]
    fn vtimezone_and_tzid_across_utc_negative_positive_and_dst() {
        // Local machine is UTC (identity) to verify exact UTC conversion of each timezone.
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VTIMEZONE
TZID:America/New_York
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
TZOFFSETTO:-0400
DTSTART:19700308T020000
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
TZOFFSETTO:-0500
DTSTART:19701101T020000
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
END:STANDARD
END:VTIMEZONE
BEGIN:VTIMEZONE
TZID:Asia/Kolkata
BEGIN:STANDARD
TZOFFSETFROM:+0530
TZOFFSETTO:+0530
DTSTART:19700101T000000
END:STANDARD
END:VTIMEZONE
BEGIN:VEVENT
UID:ny-winter
SUMMARY:NY Winter
DTSTART;TZID=America/New_York:20260115T090000
DTEND;TZID=America/New_York:20260115T100000
END:VEVENT
BEGIN:VEVENT
UID:ny-summer
SUMMARY:NY Summer
DTSTART;TZID=America/New_York:20260715T090000
DTEND;TZID=America/New_York:20260715T100000
END:VEVENT
BEGIN:VEVENT
UID:ist
SUMMARY:Mumbai Sync
DTSTART;TZID=Asia/Kolkata:20260715T150000
DTEND;TZID=Asia/Kolkata:20260715T160000
END:VEVENT
BEGIN:VEVENT
UID:utc-ev
SUMMARY:UTC Check
DTSTART;TZID=UTC:20260715T120000
DTEND;TZID=UTC:20260715T123000
END:VEVENT
END:VCALENDAR";
        // Local = UTC:
        // NY Winter 09:00 EST (-05:00) -> 14:00 UTC
        // NY Summer 09:00 EDT (-04:00) -> 13:00 UTC
        // Asia/Kolkata 15:00 (+05:30) -> 09:30 UTC
        // UTC 12:00 -> 12:00 UTC
        let winter = events(ics, Date::new(2026, 1, 15), Date::new(2026, 1, 16), &|u| u);
        assert_eq!(winter.len(), 1);
        assert_eq!(crate::date::clock(crate::date::minutes(winter[0].start), true), "14:00");
        assert_eq!(winter[0].uid, "ny-winter");

        let summer = events(ics, Date::new(2026, 7, 15), Date::new(2026, 7, 16), &|u| u);
        assert_eq!(summer.len(), 3);
        let times: Vec<(&str, String)> = summer.iter().map(|e| (e.title.as_str(), crate::date::clock(crate::date::minutes(e.start), true))).collect();
        assert_eq!(times, vec![("Mumbai Sync", "9:30".into()), ("UTC Check", "12:00".into()), ("NY Summer", "13:00".into())]);

        // Also test positive local offset (e.g. UTC+2 summer): NY Summer 09:00 EDT -> 13:00 UTC -> 15:00 local.
        let summer_plus2 = events(ics, Date::new(2026, 7, 15), Date::new(2026, 7, 16), &|u| u + 7200);
        let ny = summer_plus2.iter().find(|e| e.uid == "ny-summer").unwrap();
        assert_eq!(crate::date::clock(crate::date::minutes(ny.start), true), "15:00");
    }

    #[test]
    fn tzid_without_vtimezone_uses_builtin_dst_rules() {
        // America/Los_Angeles recurring across March 8, 2026 DST spring-forward, viewed in UTC.
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
UID:la-daily
SUMMARY:Pacific Daily
DTSTART;TZID=\"America/Los_Angeles\":20260307T100000
DTEND;TZID=\"America/Los_Angeles\":20260307T103000
RRULE:FREQ=DAILY;COUNT=3
END:VEVENT
END:VCALENDAR";
        let evs = events(ics, Date::new(2026, 3, 7), Date::new(2026, 3, 10), &|u| u);
        let times: Vec<String> = evs.iter().map(|e| format!("{} {}", Date::of(e.start).key(), crate::date::clock(crate::date::minutes(e.start), true))).collect();
        // Mar 7: PST (-8) -> 18:00 UTC; Mar 8 & 9: PDT (-7) -> 17:00 UTC
        assert_eq!(times, vec!["2026-03-07 18:00", "2026-03-08 17:00", "2026-03-09 17:00"]);
    }

    #[test]
    fn extracts_conference_urls_and_rejects_non_https() {
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
UID:e1
SUMMARY:Google Meet
DTSTART:20261224T100000Z
X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij
END:VEVENT
BEGIN:VEVENT
UID:e2
SUMMARY:Zoom via URL
DTSTART:20261224T110000Z
URL:https://us02web.zoom.us/j/123456789
END:VEVENT
BEGIN:VEVENT
UID:e3
SUMMARY:Teams via Location
DTSTART:20261224T120000Z
LOCATION:Join at https://teams.microsoft.com/l/meetup-join/19%3ameeting
END:VEVENT
BEGIN:VEVENT
UID:e4
SUMMARY:Webex via Description
DTSTART:20261224T130000Z
DESCRIPTION:Agenda:\\nPlease join <https://acme.webex.com/meet/alice>.
END:VEVENT
BEGIN:VEVENT
UID:e5
SUMMARY:Unsafe Schemes
DTSTART:20261224T140000Z
X-GOOGLE-CONFERENCE:javascript:alert(1)
URL:http://zoom.us/j/999
LOCATION:file:///C:/Windows/system32/cmd.exe
DESCRIPTION:See http://meet.google.com/abc-defg-hij or data:text/html,hi
END:VEVENT
END:VCALENDAR";
        let evs = events(ics, Date::new(2026, 12, 24), Date::new(2026, 12, 25), &|u| u);
        assert_eq!(evs.len(), 5);
        assert_eq!(evs[0].meeting_url.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(evs[1].meeting_url.as_deref(), Some("https://us02web.zoom.us/j/123456789"));
        assert_eq!(evs[2].meeting_url.as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting"));
        assert_eq!(evs[3].meeting_url.as_deref(), Some("https://acme.webex.com/meet/alice"));
        assert_eq!(evs[4].meeting_url, None);
        assert!(!is_safe_https_url("http://zoom.us/j/123"));
        assert!(!is_safe_https_url("javascript:alert(1)"));
        assert!(!is_safe_https_url("file:///etc/passwd"));
        assert!(is_safe_https_url("https://meet.google.com/abc-defg-hij"));
    }
}
