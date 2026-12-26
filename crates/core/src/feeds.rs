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

/// Multi-league game-day status parsed from ESPN's public scoreboard (NFL, NBA, MLB, NHL).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SportsGame {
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
        let date = ev.get("date").and_then(Value::as_str).unwrap_or_default();
        let today = date.starts_with(today_iso);
        let st = ev.pointer("/status/type")?;
        let state = st.get("state").and_then(Value::as_str).unwrap_or_default();
        let live = state == "in";
        let final_game = state == "post";
        let detail = st.get("shortDetail").and_then(Value::as_str).unwrap_or_default().to_string();
        let comp = ev.pointer("/competitions/0");
        let venue = comp.and_then(|c| c.pointer("/venue/fullName")).and_then(Value::as_str).unwrap_or_default().to_string();
        let broadcast = comp
            .and_then(|c| c.pointer("/broadcasts/0/names/0"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let situation = comp
            .and_then(|c| c.pointer("/situation/shortDownDistanceText").or_else(|| c.pointer("/situation/lastPlay/text")))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let url = ev
            .pointer("/links/0/href")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .unwrap_or(default_url)
            .to_string();

        let mut away = String::new();
        let mut home = String::new();
        let mut away_score = String::new();
        let mut home_score = String::new();
        let mut away_record = String::new();
        let mut home_record = String::new();
        let mut matchup = short.to_string();
        if let Some(comps) = comp.and_then(|c| c.get("competitors")).and_then(Value::as_array) {
            for c in comps {
                let side = c.get("homeAway").and_then(Value::as_str).unwrap_or_default();
                let abbr = c.pointer("/team/abbreviation").and_then(Value::as_str).unwrap_or_default().to_string();
                let score = c.get("score").and_then(Value::as_str).unwrap_or("0").to_string();
                let rec = c.pointer("/records/0/summary").and_then(Value::as_str).unwrap_or_default().to_string();
                if side == "home" {
                    (home, home_score, home_record) = (abbr, score, rec);
                } else {
                    (away, away_score, away_record) = (abbr, score, rec);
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
        return Some(SportsGame {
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
        });
    }
    None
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
