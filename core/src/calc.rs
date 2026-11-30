use crate::currency;
use crate::protocol::{Action, Item};
use crate::rates::Rates;
use regex::Regex;
use std::sync::LazyLock;

pub struct Env<'a> {
    pub rates: Option<&'a Rates>,
    pub default_currency: &'a str,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

static HOW_MANY: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^how\s+many\s+(.+?)\s+(?:are\s+)?in\s+(.+)$"));
static FILLER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(?:what\s+is|what's|whats|how\s+much\s+is|how\s+much|calculate|calc|compute|convert|solve|=)\s+")
});
static TRAILING: LazyLock<Regex> = LazyLock::new(|| re(r"[\s?=!]+$"));
static ARROW: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\s*(?:->|=>|→)\s*|\s+into\s+"));
static TIMES_X: LazyLock<Regex> = LazyLock::new(|| re(r"(\d|\))\s*[x×]\s*(\d|\()"));
static WORD_OPS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (re(r"(?i)\bplus\b"), "+"),
        (re(r"(?i)\bminus\b"), "-"),
        (re(r"(?i)\b(?:times|multiplied\s+by)\b"), "*"),
        (re(r"(?i)\b(?:divided\s+by|over)\b"), "/"),
        (re(r"÷"), "/"),
        (re(r"(?i)\s*\bsquared\b"), "^2"),
        (re(r"(?i)\s*\bcubed\b"), "^3"),
        (re(r"(?i)\b(?:square\s+root|sqrt)\s+of\s+([\d.]+)"), "sqrt($1)"),
        (re(r"(?i)\s*\b(?:percent|pct)\b"), "%"),
    ]
});

static PCT_OFF: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^([\d.]+)\s*%\s+off\s+(?:of\s+)?(.+)$"));
static PCT_ADD: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+?)\s*([+-])\s*([\d.]+)\s*%$"));
static PCT_WHAT_OF: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(.+?)\s+is\s+what\s*%\s+of\s+(.+)$"));
static PCT_OF_WHAT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(.+?)\s+is\s+([\d.]+)\s*%\s+of\s+what$"));
static PCT_CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(?:%|percent(?:age)?)?\s*change\s+(?:from\s+)?([\d.,]+)\s+to\s+([\d.,]+)$")
});
static TEMPERATURE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(-?[\d.]+)\s*(°|degrees?\s+|deg\s+)?(c|f|k|celsius|fahrenheit|kelvin)(?:\s+(?:to|in|as)\s+(?:°|degrees?\s+)?(c|f|k|celsius|fahrenheit|kelvin))?$")
});

const UNIT_TARGETS: &[(&[&str], &str)] = &[
    (&["lb", "lbs", "pound", "pounds"], "kg"),
    (&["oz", "ounce", "ounces"], "g"),
    (&["ft", "feet", "foot"], "m"),
    (&["in", "inch", "inches"], "cm"),
    (&["mi", "mile", "miles"], "km"),
    (&["yd", "yard", "yards"], "m"),
    (&["gal", "gallon", "gallons"], "L"),
    (&["mph"], "km/h"),
    (&["kg", "kgs", "kilogram", "kilograms", "kilo", "kilos"], "lb"),
    (&["g", "gram", "grams"], "oz"),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], "mi"),
    (&["cm", "centimeter", "centimeters"], "in"),
    (&["m", "meter", "meters", "metre", "metres"], "ft"),
    (&["l", "liter", "liters", "litre", "litres"], "gal"),
];

#[derive(Debug, PartialEq)]
struct Prepared {
    expr: String,
    display: String,
    percent_result: bool,
    currencies: Vec<&'static str>,
}

pub fn answer(query: &str, env: &Env) -> Option<Item> {
    let prepared = prepare(query, env.default_currency)?;
    let raw = evaluate(&prepared.expr, env.rates)?;
    let result = parse_result(&raw);

    if !prepared.currencies.is_empty() {
        if let Some(target) = result.unit.as_deref().and_then(currency::code_for) {
            return Some(currency_item(&prepared, &result, target, env.rates));
        }
    }

    let mut number = result.number.as_deref().map(|n| format_number(n, None));
    if prepared.percent_result {
        number = number.map(|n| format!("{n}%"));
    }
    let unit = result.unit.as_deref().map(pretty_unit);
    let title = match (&number, &unit) {
        (Some(n), Some(u)) => format!("{n} {u}"),
        (Some(n), None) => n.clone(),
        _ => raw.clone(),
    };
    let copy = title.replace(',', "");
    let input = conversion_head(&prepared.expr).unwrap_or(prepared.display);
    Some(
        Item::new("calc", title, if result.approx { "Approximately" } else { "" }, Action::Copy { text: copy.clone() })
            .with_input(input, "")
            .with_alt(Action::Paste { text: copy }),
    )
}

fn currency_item(prepared: &Prepared, result: &ParsedResult, target: &'static str, rates: Option<&Rates>) -> Item {
    let value = result.number.as_deref().unwrap_or("0");
    let digits = currency::decimals(target);
    let title = format!("{} {target}", format_number(value, Some(digits)));
    let copy = format_number(value, Some(digits)).replace(',', "");

    let sources: Vec<&str> = prepared.currencies.iter().copied().filter(|c| *c != target).collect();
    let mut subtitle = currency::name(target).to_string();
    if let (Some(rates), [source]) = (rates, sources.as_slice()) {
        if let Some(rate) = rates.convert(1.0, source, target) {
            let rate_text = format_number(&format!("{rate}"), Some(if rate < 1.0 { 6 } else { 4 }));
            subtitle = join_caption(&subtitle, &format!("1 {source} = {rate_text} {target}"));
        }
    }
    let input_caption = match sources.as_slice() {
        [source] => currency::name(source),
        _ => "",
    };
    let input = conversion_head(&prepared.expr).unwrap_or_else(|| prepared.display.clone());
    Item::new("currency", title, subtitle, Action::Copy { text: copy.clone() })
        .with_input(input, input_caption)
        .with_alt(Action::Paste { text: copy })
}

static CONVERSION: LazyLock<Regex> = LazyLock::new(|| re(r"^(.+)\s+(?:to|in|as)\s+[^\d\s]+$"));

fn conversion_head(expr: &str) -> Option<String> {
    CONVERSION.captures(expr).map(|c| c[1].trim().to_string())
}

fn join_caption(a: &str, b: &str) -> String {
    if a.is_empty() { b.to_string() } else { format!("{a} · {b}") }
}

fn clean(query: &str) -> String {
    let mut text = query.trim().to_string();
    text = TRAILING.replace(&text, "").into_owned();
    if let Some(c) = HOW_MANY.captures(&text) {
        text = format!("{} to {}", &c[2], &c[1]);
    }
    loop {
        let next = FILLER.replace(&text, "").into_owned();
        if next == text { break }
        text = next;
    }
    text.trim().to_string()
}

fn prepare(query: &str, default_currency: &str) -> Option<Prepared> {
    let display = clean(query);
    if display.is_empty() || display.len() > 300 {
        return None;
    }
    let mut text = ARROW.replace_all(&display, " to ").into_owned();
    for (pattern, replacement) in WORD_OPS.iter() {
        text = pattern.replace_all(&text, *replacement).into_owned();
    }
    loop {
        let next = TIMES_X.replace_all(&text, "$1*$2").into_owned();
        if next == text { break }
        text = next;
    }

    if let Some(c) = TEMPERATURE.captures(&text) {
        let degree_marked = c.get(2).is_some();
        let from = temperature_unit(&c[3], degree_marked)?;
        let to = match c.get(4) {
            Some(target) => temperature_unit(target.as_str(), true)?,
            None => match from {
                "°F" => "°C",
                _ => "°F",
            },
        };
        return Some(Prepared {
            expr: format!("{} {from} to {to}", &c[1]),
            display,
            percent_result: false,
            currencies: vec![],
        });
    }

    let mut percent_result = false;
    if let Some(c) = PCT_OFF.captures(&text) {
        text = format!("({}) * (1 - {}/100)", &c[2], &c[1]);
    } else if let Some(c) = PCT_ADD.captures(&text) {
        if !c[1].contains('%') {
            text = format!("({}) * (1 {} {}/100)", &c[1], &c[2], &c[3]);
        }
    } else if let Some(c) = PCT_WHAT_OF.captures(&text) {
        text = format!("({}) / ({}) * 100", &c[1], &c[2]);
        percent_result = true;
    } else if let Some(c) = PCT_OF_WHAT.captures(&text) {
        text = format!("({}) / ({}/100)", &c[1], &c[2]);
    } else if let Some(c) = PCT_CHANGE.captures(&text) {
        text = format!("(({b}) - ({a})) / ({a}) * 100", a = &c[1].replace(',', ""), b = &c[2].replace(',', ""));
        percent_result = true;
    }

    let tokens = rewrite_currencies(tokenize(&text));
    let currencies: Vec<&'static str> = tokens.iter().filter_map(|t| t.code).collect();
    let mut meaningful: Vec<&Token> = tokens.iter().filter(|t| t.kind != Kind::Space).collect();

    let has_digit = text.chars().any(|c| c.is_ascii_digit());
    let pair_only = currencies.len() == 2
        && meaningful.iter().all(|t| t.code.is_some() || t.is_connector());
    if !has_digit && !pair_only {
        return None;
    }

    let mut expr = join(&tokens);
    if pair_only {
        let [from, to] = [currencies[0], currencies[1]];
        expr = format!("1 {from} to {to}");
    } else if let [.., before, a, b] = meaningful.as_slice() {
        if a.code.is_some() && b.code.is_some() && before.kind == Kind::Num {
            let head = join_until_last_code(&tokens);
            expr = format!("{head} to {}", b.code.unwrap_or_default());
        }
    } else if let [a, b] = meaningful.as_slice() {
        if a.code.is_some() && b.code.is_some() {
            expr = format!("1 {} to {}", a.code.unwrap_or_default(), b.code.unwrap_or_default());
        }
    }

    meaningful.retain(|t| t.kind != Kind::Other || t.text != "(" && t.text != ")");
    match meaningful.as_slice() {
        [single] if single.kind == Kind::Num => return None,
        [num, unit] if num.kind == Kind::Num && unit.kind == Kind::Word => {
            if let Some(code) = unit.code {
                let target = if code == default_currency {
                    if code == "USD" { "EUR" } else { "USD" }
                } else {
                    default_currency
                };
                expr = format!("{} {code} to {target}", num.text);
            } else {
                let target = auto_unit_target(&unit.text)?;
                expr = format!("{} {} to {target}", num.text, unit.text);
            }
        }
        _ => {}
    }

    Some(Prepared { expr, display, percent_result, currencies })
}

fn temperature_unit(word: &str, degree_marked: bool) -> Option<&'static str> {
    match word.to_lowercase().as_str() {
        "c" | "celsius" => Some("°C"),
        "f" | "fahrenheit" => Some("°F"),
        "kelvin" => Some("K"),
        "k" if degree_marked => Some("K"),
        _ => None,
    }
}

fn auto_unit_target(unit: &str) -> Option<&'static str> {
    UNIT_TARGETS
        .iter()
        .find(|(names, _)| names.iter().any(|n| *n == unit || n.eq_ignore_ascii_case(unit) && unit.len() > 2))
        .map(|(_, target)| *target)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Num,
    Word,
    Space,
    Other,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    text: String,
    code: Option<&'static str>,
}

impl Token {
    fn new(kind: Kind, text: impl Into<String>) -> Self {
        Token { kind, text: text.into(), code: None }
    }

    fn is_connector(&self) -> bool {
        self.kind == Kind::Word && matches!(self.text.to_lowercase().as_str(), "to" | "in" | "as")
    }
}

const CURRENCY_SYMBOLS: &str = "$€£¥₹₩₽₪฿₺₫₦₴";

fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | ',' | '_')) {
                i += 1;
            }
            let mut end = i;
            while end > start && matches!(chars[end - 1], '.' | ',') {
                end -= 1;
            }
            tokens.push(Token::new(Kind::Num, normalize_number(&chars[start..end].iter().collect::<String>())));
            if end < i {
                tokens.push(Token::new(Kind::Other, chars[end..i].iter().collect::<String>()));
            }
        } else if c.is_alphabetic() || c == '°' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '°' || chars[i] == '_') {
                i += 1;
            }
            if i - start <= 3 && chars.get(i) == Some(&'$') {
                i += 1;
            }
            tokens.push(Token::new(Kind::Word, chars[start..i].iter().collect::<String>()));
        } else if CURRENCY_SYMBOLS.contains(c) {
            tokens.push(Token::new(Kind::Word, c.to_string()));
            i += 1;
        } else if c.is_whitespace() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            tokens.push(Token::new(Kind::Space, " "));
        } else {
            tokens.push(Token::new(Kind::Other, c.to_string()));
            i += 1;
        }
    }
    tokens
}

fn normalize_number(raw: &str) -> String {
    let grouped = raw.split(',').skip(1).all(|part| {
        let digits = part.split('.').next().unwrap_or("");
        digits.len() == 3
    }) && raw.contains(',')
        && raw.split(',').next().is_some_and(|head| (1..=3).contains(&head.len()));
    if grouped {
        return raw.replace(',', "");
    }
    if raw.matches(',').count() == 1 && !raw.contains('.') {
        return raw.replace(',', ".");
    }
    raw.replace('_', "")
}

fn multiplier(word: &str) -> Option<f64> {
    match word.to_lowercase().as_str() {
        "k" | "thousand" => Some(1e3),
        "m" | "mm" | "mil" | "million" | "millions" => Some(1e6),
        "b" | "bn" | "billion" | "billions" => Some(1e9),
        _ => None,
    }
}

fn rewrite_currencies(mut tokens: Vec<Token>) -> Vec<Token> {
    for token in tokens.iter_mut().filter(|t| t.kind == Kind::Word) {
        token.code = currency::code_for(&token.text);
    }
    if tokens.iter().all(|t| t.code.is_none()) {
        return tokens;
    }
    for token in tokens.iter_mut().filter(|t| t.kind == Kind::Word) {
        if currency::POUND_WORDS.contains(&token.text.to_lowercase().as_str()) {
            token.code = Some("GBP");
        }
    }

    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].kind == Kind::Num {
            let next = if tokens.get(i + 1).is_some_and(|t| t.kind == Kind::Space) { i + 2 } else { i + 1 };
            let attached = next == i + 1;
            if let Some(m) = tokens.get(next).filter(|t| t.kind == Kind::Word && t.code.is_none()).and_then(|t| {
                let long_word = t.text.len() > 2;
                if attached || long_word { multiplier(&t.text) } else { None }
            }) {
                if let Ok(value) = tokens[i].text.parse::<f64>() {
                    tokens[i].text = trim_float(value * m);
                    tokens.drain(i + 1..=next);
                    continue;
                }
            }
        }
        i += 1;
    }

    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].code.is_some() {
            let num_at = if tokens.get(i + 1).is_some_and(|t| t.kind == Kind::Space) { i + 2 } else { i + 1 };
            let prev_is_num = tokens[..i].iter().rev().find(|t| t.kind != Kind::Space).is_some_and(|t| t.kind == Kind::Num);
            if !prev_is_num && tokens.get(num_at).is_some_and(|t| t.kind == Kind::Num) {
                let code = tokens.remove(i);
                let insert_at = num_at - 1 + 1;
                tokens.insert(insert_at.min(tokens.len()), code);
                tokens.insert(insert_at, Token::new(Kind::Space, " "));
                i = insert_at + 2;
                continue;
            }
        }
        i += 1;
    }
    tokens
}

fn trim_float(value: f64) -> String {
    let text = format!("{value:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn token_text(token: &Token) -> &str {
    token.code.unwrap_or(&token.text)
}

fn join(tokens: &[Token]) -> String {
    let mut out = String::new();
    for token in tokens {
        let text = token_text(token);
        if token.code.is_some() && out.chars().last().is_some_and(|c| c.is_alphanumeric()) {
            out.push(' ');
        }
        if out.ends_with(|c: char| c.is_ascii_uppercase()) && token.kind == Kind::Num {
            out.push(' ');
        }
        out.push_str(text);
    }
    out.trim().to_string()
}

fn join_until_last_code(tokens: &[Token]) -> String {
    let last = tokens.iter().rposition(|t| t.code.is_some()).unwrap_or(tokens.len());
    join(&tokens[..last])
}

fn evaluate(expr: &str, rates: Option<&Rates>) -> Option<String> {
    let mut context = fend_core::Context::new();
    if let Some(rates) = rates {
        context.set_exchange_rate_handler_v2(rates.clone());
    }
    let result = fend_core::evaluate(expr, &mut context).ok()?;
    let main = result.get_main_result().trim().to_string();
    if main.is_empty() || main.contains('\n') {
        return None;
    }
    Some(main)
}

#[derive(Debug, PartialEq)]
struct ParsedResult {
    approx: bool,
    number: Option<String>,
    unit: Option<String>,
}

static RESULT: LazyLock<Regex> = LazyLock::new(|| re(r"^(approx\.\s+)?(-?\d[\d.]*(?:e-?\d+)?)\s*(.*)$"));

fn parse_result(raw: &str) -> ParsedResult {
    match RESULT.captures(raw) {
        Some(c) => ParsedResult {
            approx: c.get(1).is_some(),
            number: Some(c[2].to_string()),
            unit: Some(c[3].trim().to_string()).filter(|u| !u.is_empty()),
        },
        None => ParsedResult { approx: raw.starts_with("approx."), number: None, unit: None },
    }
}

fn pretty_unit(unit: &str) -> String {
    unit.replace(" / ", "/").replace(" * ", "·")
}

pub fn format_number(raw: &str, decimals: Option<usize>) -> String {
    let Ok(value) = raw.parse::<f64>() else { return raw.to_string() };
    let text = match decimals {
        Some(d) => format!("{value:.d$}"),
        None if !raw.contains(['.', 'e']) => raw.to_string(),
        None if value != 0.0 && (value.abs() >= 1e15 || value.abs() < 1e-6) => return raw.to_string(),
        None => {
            let fixed = format!("{value:.10}");
            fixed.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    };
    group(&text)
}

fn group(text: &str) -> String {
    let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("-", r));
    let (int, frac) = rest.split_once('.').map_or((rest, None), |(i, f)| (i, Some(f)));
    if int.len() < 4 || !int.chars().all(|c| c.is_ascii_digit()) {
        return text.to_string();
    }
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    match frac {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn rates() -> Rates {
        let mut per_usd = HashMap::new();
        for (code, rate) in [("USD", 1.0), ("EUR", 0.9), ("BRL", 5.0), ("GBP", 0.8), ("JPY", 150.0)] {
            per_usd.insert(code.to_string(), rate);
        }
        Rates { fetched_at: 0, per_usd }
    }

    fn run(query: &str) -> Option<(String, String)> {
        let rates = rates();
        let env = Env { rates: Some(&rates), default_currency: "BRL" };
        answer(query, &env).map(|item| (item.input, item.title))
    }

    fn title(query: &str) -> String {
        run(query).map(|(_, t)| t).unwrap_or_else(|| "<none>".into())
    }

    #[test]
    fn plain_math() {
        assert_eq!(title("2+2"), "4");
        assert_eq!(title("what is 2 + 2?"), "4");
        assert_eq!(title("sqrt(144) + 15% of 80"), "24");
        assert_eq!(title("3 x 4"), "12");
        assert_eq!(title("10 divided by 4"), "2.5");
        assert_eq!(title("5 squared"), "25");
        assert_eq!(title("1/3"), "0.3333333333");
        assert_eq!(title("2^64"), "18,446,744,073,709,551,616");
    }

    #[test]
    fn percentages_read_like_people_write_them() {
        assert_eq!(title("20% of 80"), "16");
        assert_eq!(title("15% off 80"), "68");
        assert_eq!(title("80 - 20%"), "64");
        assert_eq!(title("80 + 10%"), "88");
        assert_eq!(title("20 is what % of 80"), "25%");
        assert_eq!(title("20 is 25% of what"), "80");
        assert_eq!(title("change from 50 to 75"), "50%");
    }

    #[test]
    fn currency_in_natural_language() {
        assert_eq!(title("100 usd to brl"), "500.00 BRL");
        assert_eq!(title("100 USD in EUR"), "90.00 EUR");
        assert_eq!(title("$100 in euros"), "90.00 EUR");
        assert_eq!(title("100 dollars to reais"), "500.00 BRL");
        assert_eq!(title("100 bucks in reais"), "500.00 BRL");
        assert_eq!(title("R$ 50 to usd"), "10.00 USD");
        assert_eq!(title("50 R$ in dollars"), "10.00 USD");
        assert_eq!(title("100$ to €"), "90.00 EUR");
        assert_eq!(title("convert 100 usd to brl"), "500.00 BRL");
        assert_eq!(title("how much is 100 usd in brl?"), "500.00 BRL");
        assert_eq!(title("100 usd brl"), "500.00 BRL");
        assert_eq!(title("usd to brl"), "5.00 BRL");
        assert_eq!(title("eur brl"), "5.56 BRL");
        assert_eq!(title("1k usd in brl"), "5,000.00 BRL");
        assert_eq!(title("2.5m usd to eur"), "2,250,000.00 EUR");
        assert_eq!(title("1,000 usd to brl"), "5,000.00 BRL");
        assert_eq!(title("10,50 eur to usd"), "11.67 USD");
        assert_eq!(title("20 pounds to dollars"), "25.00 USD");
        assert_eq!(title("100 usd -> jpy"), "15,000 JPY");
        assert_eq!(title("20 gbp + 10 eur in usd"), "36.11 USD");
    }

    #[test]
    fn bare_amounts_convert_to_the_default_currency() {
        assert_eq!(title("100 usd"), "500.00 BRL");
        assert_eq!(title("100 brl"), "20.00 USD");
    }

    #[test]
    fn units_and_temperatures() {
        assert_eq!(title("5 ft to m"), "1.524 m");
        assert_eq!(title("2 miles in km"), "3.218688 km");
        assert_eq!(title("how many cm in 5 ft"), "152.4 cm");
        assert_eq!(title("32 F to C"), "0 °C");
        assert_eq!(title("32f to c"), "0 °C");
        assert_eq!(title("100 degrees c in f"), "212 °F");
        assert_eq!(title("212f"), "100 °C");
        assert_eq!(title("35 lb"), "15.87573295 kg");
        assert_eq!(title("10 mph in km/h"), "16.09344 km/h");
        assert_eq!(title("2 cups in ml"), "473.176473 ml");
    }

    #[test]
    fn leaves_non_math_alone() {
        assert_eq!(title("firefox"), "<none>");
        assert_eq!(title("42"), "<none>");
        assert_eq!(title("1password"), "<none>");
        assert_eq!(title("3pm"), "<none>");
    }

    #[test]
    fn currency_card_shows_source_and_rate() {
        let rates = rates();
        let env = Env { rates: Some(&rates), default_currency: "BRL" };
        let item = answer("100 usd to brl", &env).unwrap();
        assert_eq!(item.kind, "currency");
        assert_eq!(item.input, "100 USD");
        assert_eq!(item.input_caption, "US Dollar");
        assert_eq!(item.subtitle, "Brazilian Real · 1 USD = 5.0000 BRL");
        assert_eq!(item.action, Action::Copy { text: "500.00".into() });
    }
}
