//! `stocks`, the markets tool (docs/areas/templates.md, "Stock market"; its
//! name is the one templates were written with): the latest value and
//! change of the indices in `plugins.stocks.symbols`, one list item each,
//! from Yahoo Finance's keyless (unofficial) chart endpoint.

use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, Local, TimeZone};
use serde::Deserialize;
use serde_json::Value;
use tokio::task::JoinSet;

use super::{
    Context, Fill, FillError, FillInput, Kind, Setting, Sink,
    inputs::{Input, InputKind},
};

/// Shown when `.todayd.json` names no symbols: the S&P 500, the Nasdaq
/// Composite and the Dow Jones.
const DEFAULT_SYMBOLS: [&str; 3] = ["^GSPC", "^IXIC", "^DJI"];
const CHART_URL: &str = "https://query1.finance.yahoo.com/v8/finance/chart/";

pub struct Stocks;

#[async_trait]
impl Fill for Stocks {
    fn name(&self) -> &'static str {
        "stocks"
    }

    fn title(&self) -> &'static str {
        "Markets"
    }

    fn settings(&self) -> Vec<Setting> {
        vec![Setting {
            key: "symbols",
            label: "Indices",
            help: "Yahoo Finance symbols, one per line, in the order shown: ^GSPC (S&P 500), ^IXIC (Nasdaq), \
                   ^DJI (Dow Jones), ^N225 (Nikkei 225), ^KS11 (KOSPI) and the like.",
            kind: Kind::Lines,
            secret: false,
            default: Value::from(DEFAULT_SYMBOLS.to_vec()),
        }]
    }

    /// A section's own symbols, in place of the setting's.
    fn inputs(&self) -> Vec<Input> {
        vec![Input { key: "symbols", help: "Yahoo Finance symbols for this section, as ^GSPC,^IXIC; the ones in settings without it.", kind: InputKind::List }]
    }

    fn check_input(&self, _key: &str, value: Value) -> Result<Value, String> {
        for item in value.as_array().into_iter().flatten() {
            symbol(item.as_str().unwrap_or_default())?;
        }
        Ok(value)
    }

    async fn fill(&self, input: FillInput, ctx: &Context, out: &mut Sink) -> Result<(), FillError> {
        let lines = quotes(ctx.http(), &input.config).await?;
        out.push(&super::shortened(&lines, input.max_lines, "indices"));
        Ok(())
    }
}

/// The latest value and change of each index in `config`'s `symbols` (the
/// tool's settings; the defaults without), one list item each, as the
/// section lists them. For the section, and for the agent's markets tool
/// on the pod (`read_markets`).
pub async fn quotes(http: &reqwest::Client, config: &Value) -> Result<String, FillError> {
    let symbols = symbols(config)?;
    // Fetched side by side; dropping the set (the run stopped) aborts them.
    let mut fetches = JoinSet::new();
    for (i, symbol) in symbols.into_iter().enumerate() {
        let http = http.clone();
        fetches.spawn(async move { (i, fetch(&http, &symbol).await) });
    }
    let mut quotes = Vec::new();
    while let Some(joined) = fetches.join_next().await {
        let (i, quote) = joined.map_err(|_| FillError::Failed("A quote fetch stopped unexpectedly".to_owned()))?;
        quotes.push((i, quote?));
    }
    quotes.sort_by_key(|(i, _)| *i);
    Ok(quotes.iter().map(|(_, q)| line(q, &Local)).collect())
}

/// A symbol as Yahoo Finance writes them: a few letters, digits and
/// `^ . = -`, nothing that could be an address or a path. For a symbol
/// that comes from a template or the agent, not from settings.
pub fn symbol(text: &str) -> Result<String, String> {
    let text = text.trim();
    let fits = (1..=16).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric() || "^.=-".contains(c));
    if fits { Ok(text.to_owned()) } else { Err(format!("{text:?} isn't a symbol, such as ^GSPC or AAPL")) }
}

/// The most symbols one call of the agent's markets tool reads.
const ASKED_MOST: usize = 12;

/// The symbols a `read_markets` call asks for, from its `fields`
/// (`symbols`); empty for those of my markets section. Or why it is
/// refused, in words for the model: each a symbol (`symbol`), never an
/// address, and at most 12. The agent's tool on the pod and a local
/// journal's take the same call.
pub fn asked(fields: &serde_json::Map<String, Value>) -> Result<Vec<String>, String> {
    let symbols: Vec<String> = match fields.get("symbols") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list.iter().map(|s| symbol(s.as_str().unwrap_or_default())).collect::<Result<_, _>>()?,
        Some(_) => return Err("symbols is a list of symbols, as [\"^GSPC\", \"^IXIC\"]".into()),
    };
    if symbols.len() > ASKED_MOST {
        return Err(format!("At most {ASKED_MOST} symbols at a time"));
    }
    Ok(symbols)
}

/// `plugins.stocks.symbols`, or the defaults when it isn't set.
fn symbols(config: &Value) -> Result<Vec<String>, FillError> {
    let bad = || FillError::Config(r#"Set plugins.stocks.symbols in .todayd.json to a list like ["^GSPC", "^IXIC"]"#.to_owned());
    match config.get("symbols") {
        None | Some(Value::Null) => Ok(DEFAULT_SYMBOLS.map(str::to_owned).to_vec()),
        Some(Value::Array(list)) if !list.is_empty() => list
            .iter()
            .map(|s| s.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).ok_or_else(bad))
            .collect(),
        Some(_) => Err(bad()),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Quote {
    name: String,
    price: f64,
    previous_close: f64,
    /// Unix seconds of the price.
    time: i64,
    /// Whether the price is from a session still going; otherwise it is a
    /// close.
    open: bool,
    /// The market's offset from UTC, in seconds.
    offset: i32,
}

async fn fetch(http: &reqwest::Client, symbol: &str) -> Result<Quote, FillError> {
    let mut url = reqwest::Url::parse(CHART_URL).expect("a valid constant");
    url.path_segments_mut().expect("an http URL").pop_if_empty().push(symbol);
    url.query_pairs_mut().append_pair("range", "1d").append_pair("interval", "1d");
    let response = http.get(url).send().await.map_err(network)?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(FillError::Config(format!(
            "No quote for {symbol}; check plugins.stocks.symbols in .todayd.json"
        )));
    }
    if !status.is_success() {
        return Err(FillError::Network(format!("Yahoo Finance answered {status}")));
    }
    let text = response.text().await.map_err(network)?;
    parse(&text).ok_or_else(|| FillError::Failed(format!("Unexpected answer from Yahoo Finance for {symbol}")))
}

fn network(e: reqwest::Error) -> FillError {
    FillError::Network(
        if e.is_timeout() {
            "Yahoo Finance didn't answer in time"
        } else if e.is_connect() {
            "can't reach Yahoo Finance"
        } else {
            "the answer from Yahoo Finance broke off"
        }
        .to_owned(),
    )
}

/// The parts of a chart answer the section shows.
fn parse(json: &str) -> Option<Quote> {
    #[derive(Deserialize)]
    struct Answer {
        chart: Chart,
    }
    #[derive(Deserialize)]
    struct Chart {
        result: Option<Vec<Result>>,
    }
    #[derive(Deserialize)]
    struct Result {
        meta: Meta,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Meta {
        symbol: String,
        short_name: Option<String>,
        regular_market_price: f64,
        chart_previous_close: f64,
        regular_market_time: i64,
        gmtoffset: i32,
        current_trading_period: Option<Periods>,
    }
    #[derive(Deserialize)]
    struct Periods {
        regular: Period,
    }
    /// The latest regular session: until the next one opens, the one that
    /// ended last.
    #[derive(Deserialize)]
    struct Period {
        start: i64,
        end: i64,
    }

    let meta = serde_json::from_str::<Answer>(json).ok()?.chart.result?.into_iter().next()?.meta;
    Some(Quote {
        name: meta.short_name.unwrap_or(meta.symbol),
        price: meta.regular_market_price,
        previous_close: meta.chart_previous_close,
        time: meta.regular_market_time,
        open: meta
            .current_trading_period
            .is_some_and(|p| (p.regular.start..p.regular.end).contains(&meta.regular_market_time)),
        offset: meta.gmtoffset,
    })
}

/// One list item: `- **S&P 500** 7,757.17 +0.58% (+44.60) · 10:42`. A
/// price from an open session shows its time in `tz` (local); a close shows
/// its day in the market's own time zone, `· close Oct 21`, since in another
/// time zone the close can fall on the next morning.
fn line<Tz: TimeZone>(quote: &Quote, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let change = quote.price - quote.previous_close;
    let percent = if quote.previous_close == 0.0 { 0.0 } else { change / quote.previous_close * 100.0 };
    let sign = |x: f64| if x < 0.0 { '-' } else { '+' };
    let market = FixedOffset::east_opt(quote.offset).unwrap_or(FixedOffset::east_opt(0).expect("UTC"));
    let when = DateTime::from_timestamp(quote.time, 0).map(|t| {
        if quote.open {
            t.with_timezone(tz).format("%H:%M").to_string()
        } else {
            t.with_timezone(&market).format("close %b %-d").to_string()
        }
    });
    format!(
        "- **{}** {} {}{:.2}% ({}{}){}\n",
        quote.name,
        grouped(quote.price),
        sign(percent),
        percent.abs(),
        sign(change),
        grouped(change.abs()),
        when.map(|w| format!(" · {w}")).unwrap_or_default(),
    )
}

/// `x` with two decimals and thousands separators: `7,757.17`.
fn grouped(x: f64) -> String {
    let text = format!("{x:.2}");
    let (int, frac) = text.split_once('.').expect("two decimals");
    let (sign, digits) = int.split_at(int.starts_with('-') as usize);
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out}.{frac}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use serde_json::json;

    /// Trimmed from a real answer for ^GSPC (2026-10-21).
    const ANSWER: &str = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"^GSPC",
        "instrumentType":"INDEX","regularMarketTime":1792614681,"regularMarketPrice":7757.17,
        "longName":"S&P 500","shortName":"S&P 500","chartPreviousClose":7712.57,"priceHint":2,
        "gmtoffset":-14400,"currentTradingPeriod":{
        "pre":{"timezone":"EDT","start":1792569600,"end":1792589400,"gmtoffset":-14400},
        "regular":{"timezone":"EDT","start":1792589400,"end":1792612800,"gmtoffset":-14400},
        "post":{"timezone":"EDT","start":1792612800,"end":1792627200,"gmtoffset":-14400}}},
        "timestamp":[1792614681],"indicators":{"quote":[{}]}}],"error":null}}"#;

    #[test]
    fn symbols_default_and_must_be_a_list_of_names() {
        assert_eq!(symbols(&Value::Null).unwrap(), ["^GSPC", "^IXIC", "^DJI"]);
        assert_eq!(symbols(&json!({})).unwrap(), ["^GSPC", "^IXIC", "^DJI"]);
        assert_eq!(symbols(&json!({"symbols": [" ^N225 ", "^FTSE"]})).unwrap(), ["^N225", "^FTSE"]);
        for bad in [json!({"symbols": []}), json!({"symbols": "^GSPC"}), json!({"symbols": ["^GSPC", 3]}), json!({"symbols": [""]})] {
            assert!(matches!(symbols(&bad), Err(FillError::Config(_))), "{bad}");
        }
    }

    #[test]
    fn parses_a_chart_answer() {
        let quote = parse(ANSWER).unwrap();
        assert_eq!(
            quote,
            Quote {
                name: "S&P 500".to_owned(),
                price: 7757.17,
                previous_close: 7712.57,
                time: 1792614681,
                // 16:31, after the session's 16:00 end.
                open: false,
                offset: -14400,
            }
        );
        // An unknown symbol's answer (with status 404) and other shapes.
        assert_eq!(parse(r#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#), None);
        assert_eq!(parse("<html>"), None);
    }

    #[test]
    fn a_line_shows_value_change_and_when() {
        let quote = parse(ANSWER).unwrap();
        // 1792614681 is 2026-10-21 16:31:21 in New York (UTC-4), and
        // 05:31 the next morning in Seoul (UTC+9).
        let seoul = FixedOffset::east_opt(9 * 3600).unwrap();
        assert_eq!(line(&quote, &seoul), "- **S&P 500** 7,757.17 +0.58% (+44.60) · close Oct 21\n");
        let live = Quote { open: true, ..quote.clone() };
        assert_eq!(line(&live, &seoul), "- **S&P 500** 7,757.17 +0.58% (+44.60) · 05:31\n");
        let down = Quote { price: 980.0, previous_close: 1000.0, ..quote };
        assert_eq!(line(&down, &seoul), "- **S&P 500** 980.00 -2.00% (-20.00) · close Oct 21\n");
    }

    #[test]
    fn a_price_inside_the_session_is_open() {
        // 1792600000 is 12:46 in New York, inside 09:30 to 16:00.
        let answer = ANSWER.replace("\"regularMarketTime\":1792614681", "\"regularMarketTime\":1792600000");
        assert!(parse(&answer).unwrap().open);
        // No session in the answer: treated as a close.
        let bare = r#"{"chart":{"result":[{"meta":{"symbol":"^X","regularMarketPrice":1,
            "chartPreviousClose":1,"regularMarketTime":0,"gmtoffset":0}}]}}"#;
        assert!(!parse(bare).unwrap().open);
    }

    #[test]
    fn groups_thousands() {
        assert_eq!(grouped(0.5), "0.50");
        assert_eq!(grouped(999.999), "1,000.00");
        assert_eq!(grouped(64621.24), "64,621.24");
        assert_eq!(grouped(1234567.0), "1,234,567.00");
        assert_eq!(grouped(-1234.5), "-1,234.50");
    }

    /// Fetches real quotes; run with `cargo test -- --ignored live`.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_quotes_from_yahoo() {
        let ctx = Context::new(None);
        let quote = fetch(ctx.http(), "^GSPC").await.unwrap();
        assert!(quote.price > 0.0 && quote.previous_close > 0.0, "{quote:?}");
        assert!(matches!(fetch(ctx.http(), "NOPE123").await, Err(FillError::Config(_))));
    }
}
