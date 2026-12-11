use crate::calc::format_number;
use crate::currency;
use crate::net;
use crate::protocol::{Action, Item, Trend};
use crate::rates::Rates;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Lookup {
    Symbol { symbol: String, explicit: bool },
    Name(String),
}

#[derive(Debug, PartialEq)]
pub struct Query {
    pub lookup: Lookup,
    pub amount: Option<f64>,
    pub target: Option<&'static str>,
    pub crypto: Option<&'static str>,
}

impl Query {
    pub fn is_explicit(&self) -> bool {
        !matches!(self.lookup, Lookup::Symbol { explicit: false, .. })
    }

    pub fn label(&self) -> String {
        match &self.lookup {
            Lookup::Symbol { symbol, .. } => symbol.trim_end_matches("-USD").to_string(),
            Lookup::Name(name) => name.clone(),
        }
    }
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

const CRYPTO: &[(&[&str], &str, &str)] = &[
    (&["btc", "bitcoin", "bitcoins"], "BTC-USD", "Bitcoin"),
    (&["eth", "ether", "ethereum"], "ETH-USD", "Ethereum"),
    (&["sol", "solana"], "SOL-USD", "Solana"),
    (&["doge", "dogecoin"], "DOGE-USD", "Dogecoin"),
    (&["ltc", "litecoin"], "LTC-USD", "Litecoin"),
    (&["xrp", "ripple"], "XRP-USD", "XRP"),
    (&["ada", "cardano"], "ADA-USD", "Cardano"),
    (&["bnb"], "BNB-USD", "BNB"),
];

static CRYPTO_QUERY: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(?:([\d.,]+)\s*)?([a-z]+)(?:\s+(?:to|in|as)\s+(\S+))?(?:\s+price)?$")
});
static DOLLAR_TICKER: LazyLock<Regex> = LazyLock::new(|| re(r"^\$([A-Za-z][A-Za-z0-9.\-=^]{0,11})$"));
static KEYWORD_FIRST: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:stock|stocks|quote|ticker)\s+(?:of\s+|for\s+)?(.+)$"));
static KEYWORD_LAST: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(.+?)\s+(?:stock|stocks|share price|shares|quote|stock price)$"));
static SHARES: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^([\d.,]+)\s+(?:shares?\s+(?:of\s+)?)?(\$?)([A-Za-z][A-Za-z.]{0,7})(\s+shares?)?(?:\s+(?:to|in|as)\s+(\S+))?$")
});
static BARE_TICKER: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Z]{2,5}(?:\.[A-Z]{1,2})?$"));

fn crypto_symbol(word: &str) -> Option<(&'static str, &'static str)> {
    let lower = word.to_lowercase();
    CRYPTO.iter().find(|(names, _, _)| names.contains(&lower.as_str())).map(|(_, symbol, name)| (*symbol, *name))
}

fn parse_amount(text: &str) -> Option<f64> {
    text.replace(',', "").parse().ok()
}

pub fn parse(query: &str) -> Option<Query> {
    let q = query.trim();
    if q.is_empty() || q.len() > 60 {
        return None;
    }

    if let Some(c) = CRYPTO_QUERY.captures(q) {
        if let Some((symbol, _)) = crypto_symbol(&c[2]) {
            let target = match c.get(3) {
                Some(t) => Some(currency::code_for(t.as_str())?),
                None => None,
            };
            return Some(Query {
                lookup: Lookup::Symbol { symbol: symbol.into(), explicit: true },
                amount: c.get(1).and_then(|a| parse_amount(a.as_str())),
                target,
                crypto: crypto_symbol(&c[2]).map(|(_, name)| name),
            });
        }
    }
    if let Some(c) = DOLLAR_TICKER.captures(q) {
        return Some(Query { lookup: Lookup::Symbol { symbol: c[1].to_uppercase(), explicit: true }, amount: None, target: None, crypto: None });
    }
    if let Some(c) = SHARES.captures(q) {
        let ticker = &c[3];
        let marked = !c[2].is_empty() || c.get(4).is_some() || q.contains("share");
        let uppercase = ticker.chars().all(|ch| ch.is_ascii_uppercase() || ch == '.');
        if (marked || uppercase) && currency::code_for(ticker).is_none() {
            let target = match c.get(5) {
                Some(t) => Some(currency::code_for(t.as_str())?),
                None => None,
            };
            return Some(Query {
                lookup: Lookup::Symbol { symbol: ticker.to_uppercase(), explicit: true },
                amount: parse_amount(&c[1]),
                target,
                crypto: None,
            });
        }
    }
    for pattern in [&*KEYWORD_FIRST, &*KEYWORD_LAST] {
        if let Some(c) = pattern.captures(q) {
            let raw = c[1].trim();
            let subject = raw.trim_start_matches('$');
            let lookup = if raw.starts_with('$') || BARE_TICKER.is_match(subject) {
                Lookup::Symbol { symbol: subject.to_uppercase(), explicit: true }
            } else {
                Lookup::Name(subject.to_string())
            };
            return Some(Query { lookup, amount: None, target: None, crypto: None });
        }
    }
    if BARE_TICKER.is_match(q) && currency::code_for(q).is_none() {
        return Some(Query { lookup: Lookup::Symbol { symbol: q.into(), explicit: false }, amount: None, target: None, crypto: None });
    }
    None
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub currency: String,
    pub price: f64,
    pub previous_close: f64,
}

#[derive(Deserialize)]
struct ChartResponse {
    chart: Chart,
}

#[derive(Deserialize)]
struct Chart {
    result: Option<Vec<ChartResult>>,
}

#[derive(Deserialize)]
struct ChartResult {
    meta: Meta,
    #[serde(default)]
    indicators: Option<Indicators>,
}

#[derive(Deserialize)]
struct Indicators {
    #[serde(default)]
    quote: Vec<Closes>,
}

#[derive(Deserialize)]
struct Closes {
    #[serde(default)]
    close: Vec<Option<f64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    symbol: String,
    currency: Option<String>,
    regular_market_price: Option<f64>,
    chart_previous_close: Option<f64>,
    previous_close: Option<f64>,
    long_name: Option<String>,
    short_name: Option<String>,
    full_exchange_name: Option<String>,
}

#[derive(Deserialize)]
struct SearchResponse {
    quotes: Vec<SearchQuote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchQuote {
    symbol: String,
    quote_type: Option<String>,
}

pub struct Market {
    cache: Mutex<HashMap<String, (Instant, Quote)>>,
}

const FRESH_FOR: Duration = Duration::from_secs(60);

impl Market {
    pub fn new() -> Self {
        Market { cache: Mutex::new(HashMap::new()) }
    }

    pub fn quote(&self, symbol: &str) -> Result<Quote, String> {
        if let Some((at, quote)) = self.cache.lock().ok().and_then(|c| c.get(symbol).cloned()) {
            if at.elapsed() < FRESH_FOR {
                return Ok(quote);
            }
        }
        let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=1d", net::encode(symbol));
        let response: ChartResponse = net::get_json(&url)?;
        let meta = response.chart.result.and_then(|r| r.into_iter().next()).ok_or("no quote")?.meta;
        let price = meta.regular_market_price.ok_or("no price")?;
        let quote = Quote {
            name: meta.long_name.or(meta.short_name).unwrap_or_else(|| meta.symbol.clone()).chars().take(80).collect(),
            symbol: meta.symbol,
            exchange: meta.full_exchange_name.unwrap_or_default().chars().take(40).collect(),
            currency: meta.currency.unwrap_or_else(|| "USD".into()).to_uppercase(),
            price,
            previous_close: meta.chart_previous_close.or(meta.previous_close).unwrap_or(price),
        };
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(symbol.to_string(), (Instant::now(), quote.clone()));
        }
        Ok(quote)
    }

    fn search(&self, name: &str) -> Result<String, String> {
        let url = format!(
            "https://query1.finance.yahoo.com/v1/finance/search?q={}&quotesCount=6&newsCount=0",
            net::encode(name)
        );
        let response: SearchResponse = net::get_json(&url)?;
        response
            .quotes
            .into_iter()
            .find(|q| matches!(q.quote_type.as_deref(), Some("EQUITY" | "ETF" | "INDEX" | "CRYPTOCURRENCY" | "MUTUALFUND")))
            .map(|q| q.symbol)
            .ok_or_else(|| format!("no match for {name}"))
    }

    pub fn resolve(&self, query: &Query, rates: Option<&Rates>, default_currency: &str) -> Result<Item, String> {
        let symbol = match &query.lookup {
            Lookup::Symbol { symbol, .. } => symbol.clone(),
            Lookup::Name(name) => self.search(name)?,
        };
        let quote = self.quote(&symbol)?;
        Ok(quote_item(&quote, query, rates, default_currency))
    }
}

#[derive(Clone, Debug)]
pub struct Intraday {
    pub symbol: String,
    pub currency: String,
    pub price: f64,
    pub previous_close: f64,
    pub closes: Vec<f64>,
}

pub fn intraday(symbol: &str) -> Result<Intraday, String> {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=15m", net::encode(symbol));
    let response: ChartResponse = net::get_json(&url)?;
    let result = response.chart.result.and_then(|r| r.into_iter().next()).ok_or("no quote")?;
    let price = result.meta.regular_market_price.ok_or("no price")?;
    let closes = result
        .indicators
        .and_then(|i| i.quote.into_iter().next())
        .map(|q| q.close.into_iter().flatten().collect())
        .unwrap_or_default();
    Ok(Intraday {
        symbol: result.meta.symbol,
        currency: result.meta.currency.unwrap_or_else(|| "USD".into()).to_uppercase(),
        previous_close: result.meta.chart_previous_close.or(result.meta.previous_close).unwrap_or(price),
        price,
        closes,
    })
}

pub fn quote_item(quote: &Quote, query: &Query, rates: Option<&Rates>, default_currency: &str) -> Item {
    let change = quote.price - quote.previous_close;
    let percent = if quote.previous_close != 0.0 { change / quote.previous_close * 100.0 } else { 0.0 };
    let trend = if change > 0.0 { Trend::Up } else if change < 0.0 { Trend::Down } else { Trend::Flat };

    let wanted = query.target.or(query.crypto.map(|_| default_currency)).unwrap_or(&quote.currency);
    let total = quote.price * query.amount.unwrap_or(1.0);
    let (value, shown_currency) = match rates.and_then(|r| r.convert(total, &quote.currency, wanted)) {
        Some(converted) if wanted != quote.currency => (converted, wanted.to_string()),
        _ => (total, quote.currency.clone()),
    };
    let digits = if value.abs() < 1.0 { 6 } else { 2 };
    let number = format_number(&format!("{value}"), Some(digits));
    let title = format!("{number} {shown_currency}");

    let unit_price = format_number(&format!("{}", quote.price), Some(if quote.price.abs() < 1.0 { 6 } else { 2 }));
    let ticker = quote.symbol.trim_end_matches("-USD");
    let name = query.crypto.map(str::to_string).unwrap_or_else(|| quote.name.clone());
    let mut parts = vec![name];
    if query.amount.is_some() || shown_currency != quote.currency {
        parts.push(format!("1 {ticker} = {unit_price} {}", quote.currency));
    } else if !quote.exchange.is_empty() {
        parts.push(format!("{ticker} · {}", quote.exchange));
    }
    parts.push(format!("{}{:.2}% today", if change >= 0.0 { "+" } else { "" }, percent));

    let input = match query.amount {
        Some(amount) => format!("{} {ticker}", format_number(&format!("{amount}"), None)),
        None => ticker.to_string(),
    };
    let copy = number.replace(',', "");
    let mut item = Item::new("stock", title, parts.join(" · "), Action::Copy { text: copy })
        .with_input(input, "")
        .with_alt(Action::Open { url: format!("https://finance.yahoo.com/quote/{}", net::encode(&quote.symbol)) });
    item.trend = Some(trend);
    item
}

pub fn pending_item(query: &Query) -> Item {
    let label = query.label();
    Item::new("stock", "…", format!("Fetching {label}"), Action::Open { url: search_url(&label) })
}

pub fn missing_item(query: &Query) -> Item {
    let label = query.label();
    Item::new("stock", "No quote", format!("Nothing found for {label}"), Action::Open { url: search_url(&label) })
}

fn search_url(label: &str) -> String {
    format!("https://finance.yahoo.com/lookup?s={}", net::encode(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(q: &str) -> Option<(String, bool)> {
        match parse(q)?.lookup {
            Lookup::Symbol { symbol, explicit } => Some((symbol, explicit)),
            Lookup::Name(_) => None,
        }
    }

    #[test]
    fn recognizes_ticker_forms() {
        assert_eq!(symbol("$aapl"), Some(("AAPL".into(), true)));
        assert_eq!(symbol("AAPL"), Some(("AAPL".into(), false)));
        assert_eq!(symbol("TSLA stock"), Some(("TSLA".into(), true)));
        assert_eq!(symbol("quote $msft"), Some(("MSFT".into(), true)));
        assert_eq!(parse("tsla stock").map(|q| q.lookup), Some(Lookup::Name("tsla".into())));
        assert_eq!(parse("apple stock").map(|q| q.lookup), Some(Lookup::Name("apple".into())));
    }

    #[test]
    fn share_counts_and_targets() {
        let q = parse("10 AAPL in eur").unwrap();
        assert_eq!(q.amount, Some(10.0));
        assert_eq!(q.target, Some("EUR"));
        let q = parse("3 shares of nvda").unwrap();
        assert_eq!(q.lookup, Lookup::Symbol { symbol: "NVDA".into(), explicit: true });
    }

    #[test]
    fn crypto() {
        let q = parse("0.5 btc in brl").unwrap();
        assert_eq!(q.lookup, Lookup::Symbol { symbol: "BTC-USD".into(), explicit: true });
        assert_eq!((q.amount, q.target), (Some(0.5), Some("BRL")));
        assert!(parse("ethereum price").is_some());
    }

    #[test]
    fn leaves_currencies_units_and_words_alone() {
        assert_eq!(parse("10 USD in EUR"), None);
        assert_eq!(parse("10 kg in lb"), None);
        assert_eq!(parse("USD"), None);
        assert_eq!(parse("firefox"), None);
        assert_eq!(parse("steam"), None);
    }

    #[test]
    fn quote_card_converts_and_reports_change() {
        let quote = Quote {
            symbol: "BTC-USD".into(),
            name: "Bitcoin USD".into(),
            exchange: "CCC".into(),
            currency: "USD".into(),
            price: 100_000.0,
            previous_close: 98_000.0,
        };
        let mut per_usd = HashMap::new();
        per_usd.insert("USD".to_string(), 1.0);
        per_usd.insert("BRL".to_string(), 5.0);
        let rates = Rates { fetched_at: 0, per_usd };
        let item = quote_item(&quote, &parse("0.5 btc").unwrap(), Some(&rates), "BRL");
        assert_eq!(item.title, "250,000.00 BRL");
        assert_eq!(item.input, "0.5 BTC");
        assert_eq!(item.subtitle, "Bitcoin · 1 BTC = 100,000.00 USD · +2.04% today");
        assert_eq!(item.trend, Some(Trend::Up));
    }
}
