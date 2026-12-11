use crate::protocol::{Action, Item};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, Offset, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use regex::Regex;
use std::sync::LazyLock;

pub struct Env {
    pub now: DateTime<Utc>,
    pub local: Tz,
    pub h24: bool,
    pub month_first: bool,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

pub fn answer(query: &str, env: &Env) -> Option<Item> {
    let q = normalize(query);
    if q.is_empty() || q.len() > 80 {
        return None;
    }
    time_answer(&q, env).or_else(|| date_answer(&q, env))
}

static TRAILING: LazyLock<Regex> = LazyLock::new(|| re(r"[\s?!.]+$"));

fn normalize(query: &str) -> String {
    let lower = query.trim().to_lowercase();
    let stripped = TRAILING.replace(&lower, "");
    strip_accents(&stripped).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_accents(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            _ => c,
        })
        .collect()
}

// ---------------------------------------------------------------- time zones

const ZONE_ALIASES: &[(&[&str], &str)] = &[
    (&["pt", "pst", "pdt", "pacific", "sf", "san francisco", "silicon valley", "la", "los angeles", "seattle", "vancouver", "california"], "America/Los_Angeles"),
    (&["mt", "mst", "mdt", "mountain", "denver"], "America/Denver"),
    (&["phoenix", "arizona"], "America/Phoenix"),
    (&["ct", "cst", "cdt", "central", "chicago", "austin", "dallas", "houston", "texas"], "America/Chicago"),
    (&["et", "est", "edt", "eastern", "nyc", "ny", "new york", "boston", "miami", "atlanta", "dc", "washington", "toronto", "canada", "montreal"], "America/New_York"),
    (&["utc", "gmt", "z", "zulu"], "UTC"),
    (&["uk", "england", "britain", "london", "bst"], "Europe/London"),
    (&["ireland", "dublin"], "Europe/Dublin"),
    (&["portugal", "lisbon", "wet"], "Europe/Lisbon"),
    (&["france", "paris", "cet", "cest"], "Europe/Paris"),
    (&["germany", "berlin", "munich"], "Europe/Berlin"),
    (&["spain", "madrid", "barcelona"], "Europe/Madrid"),
    (&["italy", "rome", "milan"], "Europe/Rome"),
    (&["netherlands", "amsterdam"], "Europe/Amsterdam"),
    (&["switzerland", "zurich"], "Europe/Zurich"),
    (&["sweden", "stockholm"], "Europe/Stockholm"),
    (&["norway", "oslo"], "Europe/Oslo"),
    (&["denmark", "copenhagen"], "Europe/Copenhagen"),
    (&["finland", "helsinki"], "Europe/Helsinki"),
    (&["poland", "warsaw"], "Europe/Warsaw"),
    (&["greece", "athens", "eet", "eest"], "Europe/Athens"),
    (&["turkey", "istanbul"], "Europe/Istanbul"),
    (&["russia", "moscow", "msk"], "Europe/Moscow"),
    (&["ukraine", "kyiv", "kiev"], "Europe/Kyiv"),
    (&["israel", "tel aviv", "jerusalem"], "Asia/Jerusalem"),
    (&["uae", "dubai", "abu dhabi", "gst"], "Asia/Dubai"),
    (&["saudi arabia", "riyadh"], "Asia/Riyadh"),
    (&["egypt", "cairo"], "Africa/Cairo"),
    (&["nigeria", "lagos"], "Africa/Lagos"),
    (&["kenya", "nairobi"], "Africa/Nairobi"),
    (&["south africa", "johannesburg", "cape town"], "Africa/Johannesburg"),
    (&["india", "ist", "mumbai", "delhi", "new delhi", "bangalore", "bengaluru"], "Asia/Kolkata"),
    (&["pakistan", "karachi"], "Asia/Karachi"),
    (&["bangladesh", "dhaka"], "Asia/Dhaka"),
    (&["thailand", "bangkok", "ict"], "Asia/Bangkok"),
    (&["vietnam", "hanoi", "ho chi minh", "saigon"], "Asia/Ho_Chi_Minh"),
    (&["indonesia", "jakarta", "wib"], "Asia/Jakarta"),
    (&["singapore", "sgt"], "Asia/Singapore"),
    (&["malaysia", "kuala lumpur"], "Asia/Kuala_Lumpur"),
    (&["philippines", "manila", "pht"], "Asia/Manila"),
    (&["china", "beijing", "shanghai", "shenzhen"], "Asia/Shanghai"),
    (&["hong kong", "hkt"], "Asia/Hong_Kong"),
    (&["taiwan", "taipei"], "Asia/Taipei"),
    (&["japan", "tokyo", "osaka", "jst"], "Asia/Tokyo"),
    (&["korea", "south korea", "seoul", "kst"], "Asia/Seoul"),
    (&["australia", "sydney", "melbourne", "aest", "aedt"], "Australia/Sydney"),
    (&["perth", "awst"], "Australia/Perth"),
    (&["brisbane"], "Australia/Brisbane"),
    (&["new zealand", "nz", "auckland", "nzst", "nzdt"], "Pacific/Auckland"),
    (&["hawaii", "honolulu", "hst"], "Pacific/Honolulu"),
    (&["alaska", "anchorage", "akst"], "America/Anchorage"),
    (&["mexico", "mexico city", "cdmx"], "America/Mexico_City"),
    (&["brazil", "brasil", "sao paulo", "sp", "rio", "rio de janeiro", "brasilia", "brt", "brst"], "America/Sao_Paulo"),
    (&["argentina", "buenos aires", "art"], "America/Argentina/Buenos_Aires"),
    (&["chile", "santiago"], "America/Santiago"),
    (&["colombia", "bogota"], "America/Bogota"),
    (&["peru", "lima"], "America/Lima"),
    (&["venezuela", "caracas"], "America/Caracas"),
    (&["uruguay", "montevideo"], "America/Montevideo"),
];

struct Zone {
    tz: Tz,
    label: String,
}

fn title_case(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            if word.len() <= 4 && !word.contains(|c: char| "aeiou".contains(c)) || word.len() <= 2 {
                return word.to_uppercase();
            }
            let mut chars = word.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn zone(name: &str, env: &Env) -> Option<Zone> {
    let name = name.trim().trim_start_matches("the ").trim();
    if matches!(name, "local" | "here" | "my time" | "local time") {
        return Some(Zone { tz: env.local, label: "Local".into() });
    }
    if let Some((_, tz)) = ZONE_ALIASES.iter().find(|(aliases, _)| aliases.contains(&name)) {
        return Some(Zone { tz: tz.parse().ok()?, label: title_case(name) });
    }
    let wanted = name.replace(' ', "_");
    chrono_tz::TZ_VARIANTS
        .iter()
        .find(|tz| {
            let full = tz.name().to_lowercase();
            full == wanted || full.rsplit('/').next() == Some(wanted.as_str())
        })
        .map(|tz| Zone { tz: *tz, label: title_case(name) })
}

pub struct CityTime {
    pub label: String,
    pub time: String,
}

pub fn city_time(name: &str, env: &Env) -> Option<CityTime> {
    let zone = zone(&normalize(name), env)?;
    Some(zone_time(zone.label, zone.tz, env))
}

pub fn zone_time(label: String, tz: Tz, env: &Env) -> CityTime {
    CityTime { label, time: format_time(&env.now.with_timezone(&tz), env.h24) }
}

fn format_time(time: &DateTime<Tz>, h24: bool) -> String {
    if h24 { time.format("%H:%M").to_string() } else { time.format("%-I:%M %p").to_string() }
}

fn offset_secs(time: &DateTime<Tz>) -> i32 {
    time.offset().fix().local_minus_utc()
}

fn utc_label(secs: i32) -> String {
    let sign = if secs < 0 { '-' } else { '+' };
    let minutes = secs.abs() / 60;
    match minutes % 60 {
        0 => format!("UTC{sign}{}", minutes / 60),
        m => format!("UTC{sign}{}:{m:02}", minutes / 60),
    }
}

fn difference_label(target_secs: i32, local_secs: i32) -> String {
    let diff = target_secs - local_secs;
    if diff == 0 {
        return "Same time as you".into();
    }
    let sign = if diff < 0 { '-' } else { '+' };
    let minutes = diff.abs() / 60;
    let hours = minutes / 60;
    match minutes % 60 {
        0 => format!("{sign}{hours}h from you"),
        m => format!("{sign}{hours}h{m:02} from you"),
    }
}

fn zone_caption(time: &DateTime<Tz>) -> String {
    let abbreviation = time.format("%Z").to_string();
    let utc = utc_label(offset_secs(time));
    if abbreviation.starts_with(['+', '-']) || abbreviation == utc {
        utc
    } else {
        format!("{abbreviation} · {utc}")
    }
}

static NOW_IN: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:time|now|current time|the time|what time is it|what's the time|whats the time|time now)\s+(?:in|at)\s+(.+)$")
});
static ZONE_TIME: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?)\s+time(?:\s+now)?$"));
static CLOCK: &str = r"(noon|midnight|\d{1,2}(?::\d{2})?\s*(?:am|pm|a\.m\.|p\.m\.|h)?)";
static CONVERT: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^{CLOCK}(?:\s+(.+?))?\s+(?:in|to|as|at)\s+(.+)$")));
static FROM_ZONE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^{CLOCK}\s+(.+)$")));

fn parse_clock(text: &str) -> Option<NaiveTime> {
    let text = text.replace('.', "");
    match text.as_str() {
        "noon" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" => return NaiveTime::from_hms_opt(0, 0, 0),
        _ => {}
    }
    let lower = text.trim();
    let (body, meridiem) = if let Some(b) = lower.strip_suffix("am") {
        (b.trim(), Some(false))
    } else if let Some(b) = lower.strip_suffix("pm") {
        (b.trim(), Some(true))
    } else {
        (lower.trim_end_matches('h').trim(), None)
    };
    let (hour, minute) = match body.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (body.parse::<u32>().ok()?, 0),
    };
    if meridiem.is_none() && !body.contains(':') && !lower.ends_with('h') {
        return None;
    }
    let hour = match meridiem {
        Some(pm) if (1..=12).contains(&hour) => hour % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn time_item(time: DateTime<Tz>, target_label: &str, input: String, input_caption: String, env: &Env) -> Item {
    let local_secs = offset_secs(&env.now.with_timezone(&env.local));
    let title = format_time(&time, env.h24);
    let day = time.format("%A, %b %-d").to_string();
    let subtitle = format!("{target_label} · {day} · {} · {}", zone_caption(&time), difference_label(offset_secs(&time), local_secs));
    Item::new("time", title.clone(), subtitle, Action::Copy { text: title.clone() })
        .with_input(input, input_caption)
        .with_alt(Action::Paste { text: title })
}

fn time_answer(q: &str, env: &Env) -> Option<Item> {
    let now_local = env.now.with_timezone(&env.local);
    if matches!(q, "time" | "now" | "current time" | "what time is it" | "time now") {
        let title = format_time(&now_local, env.h24);
        let subtitle = format!("{} · {}", now_local.format("%A, %B %-d, %Y"), zone_caption(&now_local));
        return Some(Item::new("time", title.clone(), subtitle, Action::Copy { text: title.clone() }).with_alt(Action::Paste { text: title }));
    }

    if let Some(c) = NOW_IN.captures(q) {
        let target = zone(&c[1], env)?;
        let time = env.now.with_timezone(&target.tz);
        return Some(time_item(time, &target.label, format!("Now in {}", target.label), String::new(), env));
    }

    if let Some(c) = CONVERT.captures(q) {
        if let Some(clock) = parse_clock(&c[1]) {
            let source = match c.get(2) {
                Some(name) => zone(name.as_str(), env)?,
                None => Zone { tz: env.local, label: "Local".into() },
            };
            let target = zone(&c[3], env)?;
            let date = env.now.with_timezone(&source.tz).date_naive();
            let at = source.tz.from_local_datetime(&date.and_time(clock)).earliest()?;
            let input = format!("{} {}", format_time(&at, env.h24), source.label);
            return Some(time_item(at.with_timezone(&target.tz), &target.label, input, zone_caption(&at), env));
        }
    }

    if let Some(c) = FROM_ZONE.captures(q) {
        if let Some(clock) = parse_clock(&c[1]) {
            let source = zone(&c[2], env)?;
            let date = env.now.with_timezone(&source.tz).date_naive();
            let at = source.tz.from_local_datetime(&date.and_time(clock)).earliest()?;
            let input = format!("{} {}", format_time(&at, env.h24), source.label);
            return Some(time_item(at.with_timezone(&env.local), "Local", input, zone_caption(&at), env));
        }
    }

    if let Some(c) = ZONE_TIME.captures(q) {
        let target = zone(&c[1], env)?;
        let time = env.now.with_timezone(&target.tz);
        return Some(time_item(time, &target.label, format!("Now in {}", target.label), String::new(), env));
    }
    None
}

// ---------------------------------------------------------------------- dates

const MONTHS: &[&str] = &["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

fn month_number(word: &str) -> Option<u32> {
    if word.len() < 3 {
        return None;
    }
    let full = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    full.iter().position(|m| m.starts_with(word)).or_else(|| MONTHS.iter().position(|m| word.starts_with(m) && word.len() <= 4)).map(|i| i as u32 + 1)
}

fn weekday(word: &str) -> Option<Weekday> {
    match word {
        "monday" | "mon" => Some(Weekday::Mon),
        "tuesday" | "tue" | "tues" => Some(Weekday::Tue),
        "wednesday" | "wed" => Some(Weekday::Wed),
        "thursday" | "thu" | "thurs" => Some(Weekday::Thu),
        "friday" | "fri" => Some(Weekday::Fri),
        "saturday" | "sat" => Some(Weekday::Sat),
        "sunday" | "sun" => Some(Weekday::Sun),
        _ => None,
    }
}

fn next_weekday(from: NaiveDate, day: Weekday) -> NaiveDate {
    let ahead = (7 + day.num_days_from_monday() as i64 - from.weekday().num_days_from_monday() as i64) % 7;
    from + chrono::Duration::days(if ahead == 0 { 7 } else { ahead })
}

fn upcoming(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day)?;
    if this_year >= today { Some(this_year) } else { NaiveDate::from_ymd_opt(today.year() + 1, month, day) }
}

static ISO_DATE: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d{4})-(\d{1,2})-(\d{1,2})$"));
static MONTH_DAY: LazyLock<Regex> = LazyLock::new(|| re(r"^([a-z]+)\.?\s+(\d{1,2})(?:st|nd|rd|th)?(?:,?\s+(\d{4}))?$"));
static DAY_MONTH: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?([a-z]+)\.?(?:,?\s+(\d{4}))?$"));
static SLASHED: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d{1,2})/(\d{1,2})(?:/(\d{2}|\d{4}))?$"));

fn parse_date(text: &str, env: &Env) -> Option<NaiveDate> {
    let today = env.now.with_timezone(&env.local).date_naive();
    let text = text.trim().trim_start_matches("the ");
    match text {
        "today" | "now" => return Some(today),
        "tomorrow" => return today.succ_opt(),
        "yesterday" => return today.pred_opt(),
        "christmas" | "xmas" => return upcoming(today, 12, 25),
        "new year" | "new years" | "new year's" | "new year's day" | "new years day" => {
            return NaiveDate::from_ymd_opt(today.year() + 1, 1, 1);
        }
        "halloween" => return upcoming(today, 10, 31),
        "valentine's" | "valentines" | "valentine's day" | "valentines day" => return upcoming(today, 2, 14),
        _ => {}
    }
    if let Some(rest) = text.strip_prefix("next ") {
        return weekday(rest).map(|d| next_weekday(today, d));
    }
    if let Some(rest) = text.strip_prefix("last ") {
        return weekday(rest).map(|d| next_weekday(today, d) - chrono::Duration::days(7));
    }
    if let Some(day) = weekday(text) {
        return Some(next_weekday(today - chrono::Duration::days(1), day));
    }
    if let Some(c) = ISO_DATE.captures(text) {
        return NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?);
    }
    let (month, day, year) = if let Some(c) = MONTH_DAY.captures(text) {
        (month_number(&c[1])?, c[2].parse().ok()?, c.get(3).map(|y| y.as_str()))
    } else if let Some(c) = DAY_MONTH.captures(text) {
        (month_number(&c[2])?, c[1].parse().ok()?, c.get(3).map(|y| y.as_str()))
    } else if let Some(c) = SLASHED.captures(text) {
        let (a, b): (u32, u32) = (c[1].parse().ok()?, c[2].parse().ok()?);
        let (month, day) = if env.month_first { (a, b) } else { (b, a) };
        let year = c.get(3).map(|y| y.as_str());
        (month, day, year)
    } else {
        return None;
    };
    match year {
        Some(y) => {
            let mut year: i32 = y.parse().ok()?;
            if year < 100 {
                year += 2000;
            }
            NaiveDate::from_ymd_opt(year, month, day)
        }
        None => upcoming(today, month, day),
    }
}

fn shift(date: NaiveDate, amount: i64, unit: &str) -> Option<NaiveDate> {
    let n = amount.unsigned_abs();
    let forward = amount >= 0;
    match unit.trim_end_matches('s') {
        "day" => if forward { date.checked_add_days(Days::new(n)) } else { date.checked_sub_days(Days::new(n)) },
        "week" => if forward { date.checked_add_days(Days::new(n * 7)) } else { date.checked_sub_days(Days::new(n * 7)) },
        "month" => if forward { date.checked_add_months(Months::new(n as u32)) } else { date.checked_sub_months(Months::new(n as u32)) },
        "year" => if forward { date.checked_add_months(Months::new(n as u32 * 12)) } else { date.checked_sub_months(Months::new(n as u32 * 12)) },
        _ => None,
    }
}

fn plural(n: i64, unit: &str) -> String {
    if n == 1 { format!("1 {unit}") } else { format!("{n} {unit}s") }
}

fn relative(date: NaiveDate, today: NaiveDate) -> String {
    let days = (date - today).num_days();
    match days {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        d if d > 0 => format!("In {}", plural(d, "day")),
        d => format!("{} ago", plural(-d, "day")),
    }
}

fn long_date(date: NaiveDate) -> String {
    date.format("%A, %B %-d, %Y").to_string()
}

fn date_item(date: NaiveDate, input: String, env: &Env) -> Item {
    let today = env.now.with_timezone(&env.local).date_naive();
    let title = long_date(date);
    let subtitle = format!("{} · Week {}", relative(date, today), date.iso_week().week());
    Item::new("date", title.clone(), subtitle, Action::Copy { text: date.format("%Y-%m-%d").to_string() })
        .with_input(input, "")
        .with_alt(Action::Paste { text: title })
}

static IN_N: LazyLock<Regex> = LazyLock::new(|| re(r"^in\s+(\d+)\s+(days?|weeks?|months?|years?)$"));
static N_AGO: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+)\s+(days?|weeks?|months?|years?)\s+(ago|from now|from today|later)$"));
static UNTIL: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:how many\s+)?(days?|weeks?)\s+(?:until|till|til|to|before)\s+(.+)$"));
static SINCE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:how many\s+)?(days?|weeks?)\s+(?:since|after|from)\s+(.+)$"));
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:days?\s+)?between\s+(.+?)\s+and\s+(.+)$"));
static OFFSET: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?)\s*([+-])\s*(\d+)\s*(days?|weeks?|months?|years?)$"));
static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d{10})(\d{3})?$"));

fn date_answer(q: &str, env: &Env) -> Option<Item> {
    let today = env.now.with_timezone(&env.local).date_naive();

    if matches!(q, "date" | "today's date" | "todays date" | "what day is it" | "what's the date" | "whats the date") {
        return Some(date_item(today, "Today".into(), env));
    }
    if matches!(q, "week" | "week number" | "what week is it") {
        let week = today.iso_week().week();
        let title = format!("Week {week}");
        return Some(Item::new("date", title, long_date(today), Action::Copy { text: week.to_string() }));
    }
    if matches!(q, "unix" | "timestamp" | "unix time" | "epoch" | "now unix") {
        let secs = env.now.timestamp().to_string();
        return Some(Item::new("date", secs.clone(), "Unix timestamp", Action::Copy { text: secs.clone() }).with_alt(Action::Paste { text: secs }));
    }
    if let Some(c) = TIMESTAMP.captures(q) {
        let secs: i64 = c[1].parse().ok()?;
        let at = DateTime::from_timestamp(secs, 0)?.with_timezone(&env.local);
        let title = format!("{} {}", at.format("%a, %b %-d, %Y"), format_time(&at, env.h24));
        return Some(
            Item::new("date", title.clone(), "Unix timestamp in local time", Action::Copy { text: title })
                .with_input(q.to_string(), "Timestamp"),
        );
    }
    if let Some(c) = IN_N.captures(q) {
        let date = shift(today, c[1].parse().ok()?, &c[2])?;
        return Some(date_item(date, format!("In {} {}", &c[1], &c[2]), env));
    }
    if let Some(c) = N_AGO.captures(q) {
        let n: i64 = c[1].parse().ok()?;
        let date = shift(today, if &c[3] == "ago" { -n } else { n }, &c[2])?;
        return Some(date_item(date, format!("{} {} {}", &c[1], &c[2], &c[3]), env));
    }
    for (pattern, until) in [(&*UNTIL, true), (&*SINCE, false)] {
        if let Some(c) = pattern.captures(q) {
            let date = parse_date(&c[2], env)?;
            let days = if until { (date - today).num_days() } else { (today - date).num_days() };
            let (count, unit) = if c[1].starts_with("week") { (days / 7, "week") } else { (days, "day") };
            let title = plural(count, unit);
            let subtitle = format!("{} {}", if until { "Until" } else { "Since" }, long_date(date));
            return Some(Item::new("date", title, subtitle, Action::Copy { text: count.to_string() }).with_input(q.to_string(), ""));
        }
    }
    if let Some(c) = BETWEEN.captures(q) {
        let (a, b) = (parse_date(&c[1], env)?, parse_date(&c[2], env)?);
        let days = (b - a).num_days().abs();
        let title = plural(days, "day");
        let subtitle = format!("{} → {}", long_date(a.min(b)), long_date(a.max(b)));
        return Some(Item::new("date", title, subtitle, Action::Copy { text: days.to_string() }));
    }
    if let Some(c) = OFFSET.captures(q) {
        if let Some(base) = parse_date(&c[1], env) {
            let n: i64 = c[3].parse().ok()?;
            let date = shift(base, if &c[2] == "-" { -n } else { n }, &c[4])?;
            return Some(date_item(date, q.to_string(), env));
        }
    }
    let date = parse_date(q, env)?;
    if q.chars().all(|c| c.is_ascii_digit() || c == '/') && !q.contains('/') {
        return None;
    }
    Some(date_item(date, title_case(q), env))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env {
            now: Utc.with_ymd_and_hms(2026, 11, 30, 15, 0, 0).unwrap(),
            local: "America/Sao_Paulo".parse().unwrap(),
            h24: true,
            month_first: true,
        }
    }

    fn title(q: &str) -> String {
        answer(q, &env()).map(|i| i.title).unwrap_or_else(|| "<none>".into())
    }

    fn subtitle(q: &str) -> String {
        answer(q, &env()).map(|i| i.subtitle).unwrap_or_default()
    }

    #[test]
    fn current_time_in_places() {
        assert_eq!(title("time"), "12:00");
        assert_eq!(title("now in tokyo"), "00:00");
        assert_eq!(title("time in London?"), "15:00");
        assert_eq!(title("tokyo time"), "00:00");
        assert_eq!(title("what time is it in são paulo"), "12:00");
        assert_eq!(title("time in kolkata"), "20:30");
        assert!(subtitle("now in tokyo").contains("+12h from you"));
    }

    #[test]
    fn converts_clock_times_between_zones() {
        assert_eq!(title("10am pt in london"), "18:00");
        assert_eq!(title("10 am in london"), "13:00");
        assert_eq!(title("3pm est to brt"), "17:00");
        assert_eq!(title("15:30 utc in tokyo"), "00:30");
        assert_eq!(title("noon tokyo"), "00:00");
    }

    #[test]
    fn dates() {
        assert_eq!(title("today"), "Monday, November 30, 2026");
        assert_eq!(title("tomorrow"), "Tuesday, December 1, 2026");
        assert_eq!(title("in 3 weeks"), "Monday, December 21, 2026");
        assert_eq!(title("2 months ago"), "Wednesday, September 30, 2026");
        assert_eq!(title("days until christmas"), "25 days");
        assert_eq!(title("days since 2026-01-01"), "333 days");
        assert_eq!(title("dec 25"), "Friday, December 25, 2026");
        assert_eq!(title("next friday"), "Friday, December 4, 2026");
        assert_eq!(title("2026-12-25 + 10 days"), "Monday, January 4, 2027");
        assert_eq!(title("1796058285"), "Mon, Nov 30, 2026 14:04");
    }

    #[test]
    fn ignores_things_that_are_not_times() {
        assert_eq!(title("firefox"), "<none>");
        assert_eq!(title("10 usd in brl"), "<none>");
        assert_eq!(title("5 in to cm"), "<none>");
        assert_eq!(title("chrome time"), "<none>");
        assert_eq!(title("42"), "<none>");
    }
}
