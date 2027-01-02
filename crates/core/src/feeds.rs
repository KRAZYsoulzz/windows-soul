//! Parsers for the few things that come from the network, and for Steam's own files.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

/// Open-Meteo's geocoding answer: every town of that name, so the user can pick.
pub fn towns(json: &str) -> Vec<Town> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let region = [s(t, "admin1"), s(t, "country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            Some(Town { name: s(t, "name"), region, lat: t["latitude"].as_f64()?, lon: t["longitude"].as_f64()? })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

pub fn sky(code: i64) -> Sky {
    match code {
        0 | 1 => Sky::Clear,
        2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95.. => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub feels: f32,
    pub wind: f32,
    pub humidity: f32,
    pub sky: Sky,
    pub day: bool,
    /// Local hour, temperature, sky, chance of rain.
    pub hours: Vec<(u8, f32, Sky, f32)>,
    /// Date, low, high, sky.
    pub days: Vec<(Date, f32, f32, Sky)>,
}

pub fn weather(json: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let f = |x: &Value| x.as_f64().unwrap_or(0.0) as f32;
    let now = c["time"].as_str()?;
    let h = &v["hourly"];
    let hours = h["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, t)| t.as_str().is_some_and(|t| t >= now.get(..13).unwrap_or(now)))
        .take(24)
        .filter_map(|(i, t)| Some((t.as_str()?.get(11..13)?.parse().ok()?, f(&h["temperature_2m"][i]), sky(h["weather_code"][i].as_i64()?), f(&h["precipitation_probability"][i]))))
        .collect();
    let d = &v["daily"];
    let days = d["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((Date::parse(t.as_str()?)?, f(&d["temperature_2m_min"][i]), f(&d["temperature_2m_max"][i]), sky(d["weather_code"][i].as_i64()?))))
        .collect();
    Some(Weather {
        temp: f(&c["temperature_2m"]),
        feels: f(&c["apparent_temperature"]),
        wind: f(&c["wind_speed_10m"]),
        humidity: f(&c["relative_humidity_2m"]),
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        hours,
        days,
    })
}

/// The public contributions calendar of a GitHub profile: `(date, level 0-4, count)`, oldest first.
pub fn contributions(html: &str) -> Vec<(Date, u8, u32)> {
    let attr = |tag: &str, k: &str| -> Option<String> {
        let s = tag.find(&format!("{k}=\""))? + k.len() + 2;
        Some(tag[s..].split('"').next()?.to_string())
    };
    let mut counts = std::collections::HashMap::new();
    for t in html.split("<tool-tip").skip(1) {
        let (Some(id), Some(text)) = (attr(t.split('>').next().unwrap_or(""), "for"), t.split('>').nth(1)) else { continue };
        let n = text.trim_start().split(' ').next().unwrap_or("").replace(',', "").parse::<u32>().unwrap_or(0);
        counts.insert(id, n);
    }
    let mut out: Vec<_> = html
        .split("<td")
        .skip(1)
        .filter_map(|t| {
            let tag = t.split('>').next()?;
            let date = Date::parse(&attr(tag, "data-date")?)?;
            let n = attr(tag, "id").and_then(|id| counts.get(&id).copied()).unwrap_or(0);
            Some((date, attr(tag, "data-level")?.parse().ok()?, n))
        })
        .collect();
    out.sort();
    out
}

/// Hearth household snapshot (read from `hearth.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hearth {
    pub household: String,
    pub url: String,
    pub dinner: String,
    pub dinner_notes: String,
    pub chores: Vec<HearthChore>,
    pub events: Vec<HearthEvent>,
    pub groceries_left: u32,
    pub messages: Vec<HearthMsg>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HearthChore {
    pub id: String,
    pub name: String,
    pub assignee: String,
    pub done: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HearthEvent {
    pub title: String,
    pub time: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HearthMsg {
    pub id: String,
    pub author: String,
    pub body: String,
}

pub fn hearth(json: &str) -> Option<Hearth> {
    serde_json::from_str::<Hearth>(json).ok()
}

/// Single play inside a live or final scoring NFL drive, normalized to 0..=100 field yards (0 = away EZ, 100 = home EZ).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrivePlay {
    pub start_yard: f32,
    pub end_yard: f32,
    pub pass: bool,
    pub kick: bool,
    pub incomplete: bool,
    pub scoring: bool,
    pub text: String,
}

/// Multi-league game-day status parsed from ESPN's public scoreboard (NFL, NBA, MLB, NHL).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SportsGame {
    pub event_id: String,
    pub league: String,
    pub team: String,
    pub matchup: String,
    pub away: String,
    pub home: String,
    pub away_score: String,
    pub home_score: String,
    pub away_record: String,
    pub home_record: String,
    pub status: String,
    pub situation: String,
    pub venue: String,
    pub broadcast: String,
    pub url: String,
    pub live: bool,
    pub final_game: bool,
    pub today: bool,
    pub away_color: String,
    pub home_color: String,
    pub away_logo: String,
    pub home_logo: String,
    pub away_lines: Vec<String>,
    pub home_lines: Vec<String>,
    pub home_win_prob: Option<f32>,
    pub drive_plays: Vec<DrivePlay>,
    pub drive_team: String,
    pub drive_summary: String,
    pub los_yard: Option<f32>,
    pub first_down_yard: Option<f32>,
}

/// Supported ESPN public scoreboard leagues.
pub fn espn_scoreboard_url(league: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match league.trim().to_ascii_lowercase().as_str() {
        "nfl" => Some(("NFL", "https://site.api.espn.com/apis/site/v2/sports/football/nfl/scoreboard", "https://www.espn.com/nfl/scoreboard")),
        "nba" => Some(("NBA", "https://site.api.espn.com/apis/site/v2/sports/basketball/nba/scoreboard", "https://www.espn.com/nba/scoreboard")),
        "mlb" => Some(("MLB", "https://site.api.espn.com/apis/site/v2/sports/baseball/mlb/scoreboard", "https://www.espn.com/mlb/scoreboard")),
        "nhl" => Some(("NHL", "https://site.api.espn.com/apis/site/v2/sports/hockey/nhl/scoreboard", "https://www.espn.com/nhl/scoreboard")),
        _ => None,
    }
}

/// ESPN public team endpoint (includes `team.nextEvent` when a team doesn't play today).
pub fn espn_team_url(league: &str, team_abbr: &str) -> Option<String> {
    let abbr = team_abbr.trim().to_ascii_lowercase();
    if abbr.is_empty() || !abbr.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let path = match league.trim().to_ascii_lowercase().as_str() {
        "nfl" => "football/nfl",
        "nba" => "basketball/nba",
        "mlb" => "baseball/mlb",
        "nhl" => "hockey/nhl",
        _ => return None,
    };
    Some(format!("https://site.api.espn.com/apis/site/v2/sports/{path}/teams/{abbr}"))
}

/// Parse a team's upcoming game from ESPN's `/teams/{abbr}` response (`team.nextEvent[0]`).
pub fn team_next_game_from_espn(json: &str, league: &str, team_abbr: &str, today_iso: &str, default_url: &str) -> Option<SportsGame> {
    let team = team_abbr.trim().to_ascii_uppercase();
    if team.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(json).ok()?;
    let ev = v.pointer("/team/nextEvent/0")?;
    let mut g = parse_espn_event(ev, league, team.clone(), today_iso, default_url)?;
    // ESPN's /teams/{abbr} endpoint puts the team's color on `/team/color` rather than inside `nextEvent`.
    if let Some(root_col) = v.pointer("/team/color").and_then(Value::as_str).map(|s| s.trim().trim_start_matches('#')) {
        if root_col.len() == 6 {
            if g.home.eq_ignore_ascii_case(&team) && g.home_color.is_empty() {
                g.home_color = root_col.to_string();
            } else if g.away.eq_ignore_ascii_case(&team) && g.away_color.is_empty() {
                g.away_color = root_col.to_string();
            }
        }
    }
    Some(g)
}

/// Parse a team spec list like `"DAL, nba:DAL, mlb:TEX"` into `(league, team)` pairs.
pub fn parse_sports_teams(spec: &str) -> Vec<(String, String)> {
    spec.split([',', ';'])
        .filter_map(|raw| {
            let s = raw.trim();
            if s.is_empty() {
                return None;
            }
            let (league, team) = match s.split_once(':') {
                Some((l, t)) => (l.trim().to_ascii_lowercase(), t.trim().to_ascii_uppercase()),
                None => ("nfl".to_string(), s.to_ascii_uppercase()),
            };
            (espn_scoreboard_url(&league).is_some() && !team.is_empty()).then_some((league, team))
        })
        .collect()
}

pub fn nfl_game_from_espn(json: &str, team_abbr: &str, today_iso: &str) -> Option<SportsGame> {
    game_from_espn(json, "NFL", team_abbr, today_iso, "https://www.espn.com/nfl/scoreboard")
}

/// Parse every game on an ESPN league scoreboard JSON (`NFL`, `NBA`, `MLB`, `NHL`).
pub fn league_games_from_espn(json: &str, league: &str, today_iso: &str, default_url: &str) -> Vec<SportsGame> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let Some(events) = v.get("events").and_then(Value::as_array) else { return vec![] };
    let mut out = Vec::new();
    for ev in events {
        if let Some(g) = parse_espn_event(ev, league, String::new(), today_iso, default_url) {
            out.push(g);
        }
    }
    out.sort_by_key(|g| (!g.live, !g.today, g.final_game));
    out
}

pub fn game_from_espn(json: &str, league: &str, team_abbr: &str, today_iso: &str, default_url: &str) -> Option<SportsGame> {
    let team = team_abbr.trim().to_ascii_uppercase();
    if team.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(json).ok()?;
    for ev in v.get("events")?.as_array()? {
        let short = ev.get("shortName").and_then(Value::as_str).unwrap_or_default();
        if !short.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| t.eq_ignore_ascii_case(&team)) {
            continue;
        }
        return parse_espn_event(ev, league, team, today_iso, default_url);
    }
    None
}

fn parse_espn_event(ev: &Value, league: &str, team: String, today_iso: &str, default_url: &str) -> Option<SportsGame> {
    let short = ev.get("shortName").and_then(Value::as_str).unwrap_or_default();
    let event_id = ev.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let date = ev.get("date").and_then(Value::as_str).unwrap_or_default();
    let today = date.starts_with(today_iso);
    let st = ev.pointer("/status/type").or_else(|| ev.pointer("/competitions/0/status/type"))?;
    let state = st.get("state").and_then(Value::as_str).unwrap_or_default();
    let live = state == "in";
    let final_game = state == "post";
    let detail = st.get("shortDetail").and_then(Value::as_str).unwrap_or_default().to_string();
    let comp = ev.pointer("/competitions/0");
    let venue = comp.and_then(|c| c.pointer("/venue/fullName")).and_then(Value::as_str).unwrap_or_default().to_string();
    let broadcast = comp.and_then(|c| c.pointer("/broadcasts/0/names/0")).and_then(Value::as_str).unwrap_or_default().to_string();
    let situation = comp.and_then(|c| c.pointer("/situation/shortDownDistanceText").or_else(|| c.pointer("/situation/lastPlay/text"))).and_then(Value::as_str).unwrap_or_default().to_string();
    let url = ev.pointer("/links/0/href").and_then(Value::as_str).filter(|u| u.starts_with("https://")).unwrap_or(default_url).to_string();

    let mut away = String::new();
    let mut home = String::new();
    let mut away_score = String::new();
    let mut home_score = String::new();
    let mut away_record = String::new();
    let mut home_record = String::new();
    let mut away_color = String::new();
    let mut home_color = String::new();
    let mut away_logo = String::new();
    let mut home_logo = String::new();
    let mut away_lines = Vec::new();
    let mut home_lines = Vec::new();
    let mut matchup = short.to_string();
    let home_win_prob = comp
        .and_then(|c| c.pointer("/situation/lastPlay/probability/homeWinPercentage"))
        .and_then(Value::as_f64)
        .map(|p| (p as f32).clamp(0.0, 1.0));
    if let Some(comps) = comp.and_then(|c| c.get("competitors")).and_then(Value::as_array) {
        for c in comps {
            let side = c.get("homeAway").and_then(Value::as_str).unwrap_or_default();
            let abbr = c.pointer("/team/abbreviation").and_then(Value::as_str).unwrap_or_default().to_string();
            let score = c.get("score").and_then(Value::as_str).unwrap_or("0").to_string();
            let rec = c.pointer("/records/0/summary").and_then(Value::as_str).unwrap_or_default().to_string();
            let col = c.pointer("/team/color").and_then(Value::as_str).unwrap_or_default().trim().trim_start_matches('#').to_string();
            let logo = c
                .pointer("/team/logo")
                .or_else(|| c.pointer("/team/logos/0/href"))
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://"))
                .unwrap_or_default()
                .to_string();
            let lines: Vec<String> = c
                .get("linescores")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.get("value").and_then(Value::as_f64).map(|n| (n.round() as i32).to_string()))
                        .collect()
                })
                .unwrap_or_default();
            if side == "home" {
                (home, home_score, home_record, home_color, home_logo, home_lines) = (abbr, score, rec, col, logo, lines);
            } else {
                (away, away_score, away_record, away_color, away_logo, away_lines) = (abbr, score, rec, col, logo, lines);
            }
        }
        if !away.is_empty() && !home.is_empty() {
            if live || final_game {
                matchup = format!("{away} {away_score} – {home} {home_score}");
            } else {
                matchup = format!("{away} @ {home}");
            }
        }
    }
    Some(SportsGame {
        event_id,
        league: league.to_ascii_uppercase(),
        team,
        matchup,
        away,
        home,
        away_score,
        home_score,
        away_record,
        home_record,
        status: detail,
        situation,
        venue,
        broadcast,
        url,
        live,
        final_game,
        today,
        away_color,
        home_color,
        away_logo,
        home_logo,
        away_lines,
        home_lines,
        home_win_prob,
        drive_plays: vec![],
        drive_team: String::new(),
        drive_summary: String::new(),
        los_yard: None,
        first_down_yard: None,
    })
}

/// Parse ESPN's public NFL game summary JSON to extract the live drive (or final scoring drive)
/// with exact 0..=100 yard coordinates, pass vs. rush classification, LOS, and 1st-down line.
pub fn attach_nfl_drive(g: &mut SportsGame, summary_json: &str) {
    let Ok(v) = serde_json::from_str::<Value>(summary_json) else { return };
    let current = v.pointer("/drives/current");
    let previous = v.pointer("/drives/previous").and_then(Value::as_array);
    let drive = if g.live {
        current.or_else(|| previous.and_then(|a| a.last()))
    } else {
        previous
            .and_then(|a| a.iter().rev().find(|d| d.get("isScore").and_then(Value::as_bool).unwrap_or(false)))
            .or_else(|| previous.and_then(|a| a.last()))
            .or(current)
    };
    let Some(drive) = drive else { return };
    let team = drive.pointer("/team/abbreviation").and_then(Value::as_str).unwrap_or_default().to_string();
    let desc = drive.get("description").and_then(Value::as_str).unwrap_or_default().to_string();
    let result = drive.get("displayResult").or_else(|| drive.get("result")).and_then(Value::as_str).unwrap_or_default();
    g.drive_team = team.clone();
    g.drive_summary = if !result.is_empty() && !desc.is_empty() {
        format!("{team} · {result} ({desc})")
    } else if !desc.is_empty() {
        format!("{team} · {desc}")
    } else {
        String::new()
    };

    // Map `yardsToEndzone` (100 -> 0) onto left-to-right 0..=100 field:
    // Away offense drives LEFT -> RIGHT (towards home EZ at 100); Home offense drives RIGHT -> LEFT (towards away EZ at 0).
    let away_offense = team.eq_ignore_ascii_case(&g.away);
    let to_field = |yte: f64| -> f32 {
        let y = yte.clamp(0.0, 100.0) as f32;
        if away_offense { 100.0 - y } else { y }
    };

    let Some(plays) = drive.get("plays").and_then(Value::as_array) else { return };
    let mut out = Vec::new();
    let mut last_end: Option<f32> = None;
    let mut last_dist: Option<f32> = None;
    for p in plays {
        let kind = p.pointer("/type/text").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
        let text = p.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
        if kind.contains("timeout") || kind.contains("end period") || kind.contains("two-minute") || kind.contains("kickoff") || kind.contains("extra point") {
            continue;
        }
        let Some(s_yte) = p.pointer("/start/yardsToEndzone").and_then(Value::as_f64) else { continue };
        let e_yte = p.pointer("/end/yardsToEndzone").and_then(Value::as_f64).unwrap_or(s_yte);
        let start_yard = to_field(s_yte);
        let end_yard = to_field(e_yte);
        let tl = text.to_ascii_lowercase();
        let kick = kind.contains("field goal") || kind.contains("punt") || tl.contains("field goal");
        let pass = !kick && (kind.contains("pass") || kind.contains("sack") || tl.contains(" pass "));
        let incomplete = pass && (kind.contains("incompletion") || tl.contains("incomplete"));
        let scoring = p.get("scoringPlay").and_then(Value::as_bool).unwrap_or(false);
        let end_yard = if kick && scoring {
            if away_offense { 100.0 } else { 0.0 }
        } else {
            end_yard
        };
        last_end = Some(end_yard);
        if let Some(d) = p.pointer("/end/distance").and_then(Value::as_f64) {
            if d > 0.0 && d <= 40.0 {
                last_dist = Some(d as f32);
            }
        }
        out.push(DrivePlay { start_yard, end_yard, pass, kick, incomplete, scoring, text });
    }
    if out.len() > 8 {
        let skip = out.len() - 8;
        out.drain(..skip);
    }
    g.drive_plays = out;
    if let Some(los) = last_end {
        g.los_yard = Some(los);
        if let Some(dist) = last_dist {
            let fd = if away_offense { (los + dist).min(100.0) } else { (los - dist).max(0.0) };
            g.first_down_yard = Some(fd);
        }
    }
}

/// `"key" "value"` pairs anywhere in a Valve KeyValues file.
pub fn vdf<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    text.lines()
        .filter_map(|l| {
            let mut q = l.split('"');
            q.next()?;
            let k = q.next()?;
            q.next()?;
            let v = q.next()?;
            k.eq_ignore_ascii_case(key).then_some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_a_london() {
        let t = towns(
            r#"{"results":[{"name":"London","admin1":"England","country":"United Kingdom","latitude":51.5,"longitude":-0.1},{"name":"London","admin1":"Ontario","country":"Canada","latitude":42.9,"longitude":-81.2}]}"#,
        );
        assert_eq!(t[1].region, "Ontario, Canada");
        assert!(towns("{}").is_empty() && towns("x").is_empty());
    }
    #[test]
    fn reads_weather() {
        let w = weather(
            r#"{"current":{"time":"2026-12-24T11:15","temperature_2m":5.1,"apparent_temperature":2.0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1},
          "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00"],"temperature_2m":[4,5,6],"weather_code":[3,61,0],"precipitation_probability":[1,2,3]},
          "daily":{"time":["2026-12-24"],"temperature_2m_min":[1],"temperature_2m_max":[7],"weather_code":[95]}}"#,
        )
        .unwrap();
        assert_eq!((w.sky, w.hours.len(), w.hours[0].0, w.days[0].3), (Sky::Rain, 2, 11, Sky::Storm));
        assert!(weather("{}").is_none());
    }
    #[test]
    fn reads_hearth_snapshot() {
        let h = hearth(r#"{"household":"My Hearth","dinner":"Tacos","chores":[{"name":"Dishes","assignee":"Alex","done":false}]}"#).unwrap();
        assert_eq!(h.household, "My Hearth");
        assert_eq!(h.dinner, "Tacos");
        assert_eq!(h.chores.len(), 1);
        assert!(hearth("not json").is_none());
    }
    #[test]
    fn reads_nfl_espn() {
        let j = r#"{"events":[{"shortName":"PHI @ DAL","date":"2026-12-27T21:25Z","status":{"type":{"state":"pre","shortDetail":"Sun 3:25 PM"}}}]}"#;
        let g = nfl_game_from_espn(j, "DAL", "2026-12-27").unwrap();
        assert_eq!(g.matchup, "PHI @ DAL");
        assert!(g.today);
        assert!(!g.live);
        assert!(nfl_game_from_espn(j, "KC", "2026-12-27").is_none());
        assert_eq!(parse_sports_teams("DAL, nba:DAL, mlb:TEX, bad:XX"), vec![("nfl".into(), "DAL".into()), ("nba".into(), "DAL".into()), ("mlb".into(), "TEX".into())]);
    }
    #[test]
    fn reads_team_next_event() {
        let j = r#"{"team":{"color":"20864c","nextEvent":[{"id":"401","shortName":"CHI @ DAL","date":"2027-01-03T01:00Z","competitions":[{"status":{"type":{"state":"pre","shortDetail":"1/2 - 8:00 PM EST"}},"competitors":[{"homeAway":"home","team":{"abbreviation":"DAL","logos":[{"href":"https://a.espncdn.com/i/teamlogos/nhl/500/dal.png"}]},"score":"0"},{"homeAway":"away","team":{"abbreviation":"CHI"},"score":"0"}]}]}]}}"#;
        let g = team_next_game_from_espn(j, "NHL", "dal", "2027-01-01", "https://www.espn.com/nhl/scoreboard").unwrap();
        assert_eq!(g.league, "NHL");
        assert_eq!(g.team, "DAL");
        assert_eq!(g.matchup, "CHI @ DAL");
        assert_eq!(g.status, "1/2 - 8:00 PM EST");
        assert_eq!(g.home_color, "20864c");
        assert_eq!(g.home_logo, "https://a.espncdn.com/i/teamlogos/nhl/500/dal.png");
        assert!(!g.live && !g.today && !g.final_game);
        assert_eq!(espn_team_url("nhl", "DAL").as_deref(), Some("https://site.api.espn.com/apis/site/v2/sports/hockey/nhl/teams/dal"));
        assert!(espn_team_url("nhl", "../bad").is_none());
    }
    #[test]
    fn reads_contributions() {
        let h = r#"<td data-date="2026-12-24" id="d-0-1" data-level="3" role="x"></td><td data-date="2026-12-23" id="d-0-0" data-level="0"></td>
          <tool-tip id="t1" for="d-0-1" x>13 contributions on December 24th.</tool-tip><tool-tip for="d-0-0">No contributions on December 23rd.</tool-tip>"#;
        assert_eq!(contributions(h), [(Date::new(2026, 12, 23), 0, 0), (Date::new(2026, 12, 24), 3, 13)]);
    }
    #[test]
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
}
