//! Todayd's keys (docs/epics/beta-credits.md, CRED-1): the service's own key
//! for a provider, released to a sandbox of a good image when it first
//! needs one (kms.rs in a sandbox; a stand-in in tests) and held here, in
//! the pod process's memory, until the process ends.
//!
//! The person drives the agent, so they are the one to keep the key from.
//! Nothing here is written to a file, a log, the prompts log, `usage.jsonl`
//! or an answer: a key leaves this module only into a `Ready`, which puts
//! it in the request's header to its provider and nowhere else. The code
//! that holds the keys is kept to this module so it can move to a broker
//! later (the epic, Out of scope).
//!
//! The catalog of credits (CRED-2: the models on Todayd's keys, their
//! prices and the defaults) is had the same way, from the control plane,
//! once a session: it goes with the keys, since a pod uses Todayd's keys
//! only at Todayd's prices.
//!
//! The credits (CRED-3; `Meter`): each call and search on Todayd's keys is
//! counted here from the provider's own usage, at the catalog's prices, and
//! spent from blocks drawn from the control plane by a meter whose key only
//! this process holds (`todayd_core::attest::meter`).

use todayd_core::{
    attest::meter::{self, Spent},
    catalog::Catalog,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    thread,
    fmt,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// A key as released: its text, never printed.
pub struct Secret(String);

impl Secret {
    pub fn new(text: String) -> Self {
        Self(text)
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    /// Its bytes written over before the memory is given back.
    fn drop(&mut self) {
        // SAFETY: zeros are valid UTF-8, and the string is dropped next.
        for b in unsafe { self.0.as_bytes_mut() } {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// Where Todayd's key for a provider comes from. Blocks: called from a
/// run's thread, once a session for each provider.
pub trait Release: Send + Sync {
    /// The key for `provider` (`anthropic`, `google`, `brave`, `x`), or why
    /// there is none, in words for people: it may be shown where the
    /// request was asked.
    fn release(&self, provider: &str) -> Result<Secret, String>;
}

/// Where the catalog of credits comes from (`GET /catalog` on the control
/// plane; a stand-in in tests). Blocks.
pub type Catalogs = Arc<dyn Fn() -> Result<Catalog, String> + Send + Sync>;

/// The catalog from the control plane at `control` (`https://api.todayd.app`,
/// from the image: an address a device gave could have it say anything).
/// Asked on a thread of its own with its own runtime, as KMS is (kms.rs):
/// it is called from any thread, async ones too.
pub fn from_control(control: String) -> Catalogs {
    Arc::new(move || {
        let url = format!("{}/catalog", control.trim_end_matches('/'));
        let asked = async move {
            let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
            let answer = http.get(&url).send().await.map_err(|e| format!("the control plane didn't answer: {e}"))?;
            if !answer.status().is_success() {
                return Err(format!("the control plane answered {}", answer.status()));
            }
            let bytes = answer.bytes().await.map_err(|e| format!("the control plane's answer was cut off: {e}"))?;
            serde_json::from_slice::<Catalog>(&bytes).map_err(|e| format!("the catalog isn't one: {e}"))
        };
        thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(asked))
            .join()
            .unwrap_or_else(|_| Err("the catalog's thread failed".into()))
    })
}

/// How long a failed release is remembered before it is tried again, so a
/// routine asking every few seconds doesn't call KMS each time.
const FAILED_FOR: Duration = Duration::from_secs(60);

enum Held<T> {
    Got(Arc<T>),
    Failed(String, Instant),
}

impl<T> Held<T> {
    fn now(&self) -> Option<Result<Arc<T>, String>> {
        match self {
            Held::Got(it) => Some(Ok(it.clone())),
            Held::Failed(why, at) if at.elapsed() < FAILED_FOR => Some(Err(why.clone())),
            Held::Failed(..) => None,
        }
    }
}

/// The keys released so far, by provider.
pub struct Service {
    release: Arc<dyn Release>,
    held: Mutex<HashMap<String, Held<Secret>>>,
    /// One release at a time: two runs starting together ask once.
    turn: Mutex<()>,
    /// When a release after a refusal last brought the refused key again,
    /// by provider (`renewed`).
    same: Mutex<HashMap<String, Instant>>,
    catalogs: Catalogs,
    catalog: Mutex<Option<Held<Catalog>>>,
    catalog_turn: Mutex<()>,
    /// The credits spent on Todayd's keys: none where they aren't counted
    /// (a test of the keys alone).
    meter: RwLock<Option<Arc<Meter>>>,
}

impl Service {
    pub fn new(release: Arc<dyn Release>, catalogs: Catalogs) -> Self {
        Self { release, held: Mutex::default(), turn: Mutex::new(()), same: Mutex::default(), catalogs, catalog: Mutex::default(), catalog_turn: Mutex::new(()), meter: RwLock::default() }
    }

    /// Counts what is spent on Todayd's keys in `meter` from now on.
    pub fn set_meter(&self, meter: Arc<Meter>) {
        *self.meter.write().unwrap() = Some(meter);
    }

    pub fn meter(&self) -> Option<Arc<Meter>> {
        self.meter.read().unwrap().clone()
    }

    /// Whether a request may start on Todayd's keys: credits are held, or
    /// drawn now (blocking), and the minute's aren't spent. Why not, in
    /// words for where it was asked.
    pub fn spendable(&self) -> Result<(), String> {
        let Some(meter) = self.meter() else { return Ok(()) };
        let catalog = self.catalog().map_err(|why| format!("Todayd's prices couldn't be had: {why}"))?;
        meter.spendable(&catalog)
    }

    /// One call on Todayd's key counted: its tokens at the catalog's
    /// price. The credits it cost, kept on its line of the usage.
    pub fn charge_call(&self, model: &str, input: u64, output: u64, cache_write: u64, cache_write_1h: u64, cache_read: u64) -> Option<f64> {
        let (Some(meter), Some(Ok(catalog))) = (self.meter(), self.catalog_held()) else { return None };
        // A model not on the catalog never runs on Todayd's key (`Agent::for_run`).
        let rate = catalog.rate(model)?;
        let usd = rate.usd(input, output, cache_write, cache_write_1h, cache_read);
        let credits = catalog.credits(usd);
        meter.charge(model, credits, usd);
        Some(credits)
    }

    /// One search on Todayd's key counted; the credits it cost.
    pub fn charge_search(&self) -> Option<f64> {
        let (Some(meter), Some(Ok(catalog))) = (self.meter(), self.catalog_held()) else { return None };
        let credits = catalog.credits(catalog.search);
        meter.charge(SEARCH, credits, catalog.search);
        Some(credits)
    }

    /// One post read through X's API on Todayd's key counted, at `usd`
    /// (`x::READ_USD`); the credits it cost.
    pub fn charge_post(&self, usd: f64) -> Option<f64> {
        let (Some(meter), Some(Ok(catalog))) = (self.meter(), self.catalog_held()) else { return None };
        let credits = catalog.credits(usd);
        meter.charge(POST, credits, usd);
        Some(credits)
    }

    /// Asks for the catalog on a thread of its own, so the settings show
    /// todayd's models and prices before the first answer needs them.
    pub fn fetch_soon(self: &Arc<Self>) {
        let service = self.clone();
        thread::spawn(move || {
            if let Err(why) = service.catalog() {
                eprintln!("Todayd's catalog of credits couldn't be had: {why}");
            }
        });
    }

    /// The catalog of credits: the one held, else asked for now. Blocks.
    pub fn catalog(&self) -> Result<Arc<Catalog>, String> {
        if let Some(held) = self.catalog_held() {
            return held;
        }
        let _turn = self.catalog_turn.lock().unwrap();
        if let Some(held) = self.catalog_held() {
            return held;
        }
        let got = (self.catalogs)().and_then(|c| c.check().map(|()| Arc::new(c)));
        *self.catalog.lock().unwrap() = Some(match &got {
            Ok(c) => Held::Got(c.clone()),
            Err(why) => Held::Failed(why.clone(), Instant::now()),
        });
        got
    }

    /// The catalog if it is held, asking for nothing: what settings show.
    pub fn catalog_held(&self) -> Option<Result<Arc<Catalog>, String>> {
        self.catalog.lock().unwrap().as_ref()?.now()
    }

    /// todayd's key for `provider`: the one held, else released now.
    pub fn key(&self, provider: &str) -> Result<Arc<Secret>, String> {
        if let Some(held) = self.held(provider) {
            return held;
        }
        let _turn = self.turn.lock().unwrap();
        // Released by another run while this one waited.
        if let Some(held) = self.held(provider) {
            return held;
        }
        self.release_now(provider)
    }

    /// Releases `provider`'s key and holds what came: called with `turn` held.
    fn release_now(&self, provider: &str) -> Result<Arc<Secret>, String> {
        let released = self.release.release(provider).map(Arc::new);
        let mut all = self.held.lock().unwrap();
        match released {
            Ok(key) => {
                all.insert(provider.to_owned(), Held::Got(key.clone()));
                Ok(key)
            }
            Err(why) => {
                all.insert(provider.to_owned(), Held::Failed(why.clone(), Instant::now()));
                Err(why)
            }
        }
    }

    /// Another key for `provider` than `refused`, which its provider just
    /// refused (CRED-7: replaced in KMS, and the old one revoked): the one
    /// held if another run had it already, else released again now. `None`
    /// when the release brings the same key, or nothing: the refusal is
    /// then said. A release that brought the same key isn't asked again
    /// for a minute, so runs failing together ask KMS once.
    pub fn renewed(&self, provider: &str, refused: &str) -> Option<Arc<Secret>> {
        let other = |held: Option<Result<Arc<Secret>, String>>| held.and_then(Result::ok).filter(|key| key.text() != refused);
        if let Some(key) = other(self.held(provider)) {
            return Some(key);
        }
        let _turn = self.turn.lock().unwrap();
        if let Some(key) = other(self.held(provider)) {
            return Some(key);
        }
        let mut same = self.same.lock().unwrap();
        if same.get(provider).is_some_and(|at| at.elapsed() < FAILED_FOR) {
            return None;
        }
        let got = self.release_now(provider).ok().filter(|key| key.text() != refused);
        match got {
            Some(_) => same.remove(provider),
            None => same.insert(provider.to_owned(), Instant::now()),
        };
        got
    }

    fn held(&self, provider: &str) -> Option<Result<Arc<Secret>, String>> {
        self.held.lock().unwrap().get(provider)?.now()
    }

    /// Forgets every key held: the next run releases them again. At each
    /// unlock, so a key replaced in KMS is taken by the next session's
    /// first run (CRED-7).
    pub fn forget(&self) {
        self.held.lock().unwrap().clear();
        self.same.lock().unwrap().clear();
    }
}

/// What the web's searches are kept under among the models.
pub const SEARCH: &str = "search";
/// What the posts read through X's API are kept under among the models.
pub const POST: &str = "x-post";

/// Credits left of a block under which another is drawn, before the
/// request that would need it: $0.10.
const LOW: f64 = 1.0;
/// How long a draw that brought nothing holds: until then a request is
/// refused without asking the control plane again, which every look of
/// the agent's would at zero (the host's sandboxes share its limit by
/// address). A grant of mine is taken by the first request after it.
const DRY_FOR: Duration = Duration::from_secs(30);
/// How often a meter that spends reports (the developer: every 5 minutes,
/// and at the session's end).
pub const EVERY: Duration = Duration::from_secs(300);

/// The words when the credits ran out.
pub const RUN_OUT: &str = "Todayd's credits have run out; more come from the person who invited you";

/// How the meter reaches the control plane (`ToControl`; a stand-in in
/// tests). Blocks.
pub trait Metering: Send + Sync {
    fn open(&self, open: &meter::Open) -> Result<meter::Answer, String>;
    fn report(&self, signed: &meter::Signed) -> Result<meter::Answer, String>;
}

/// The control plane at the address the image names (`TODAYD_CONTROL`),
/// as for the catalog: never one a device gave.
pub struct ToControl {
    pub control: String,
}

impl ToControl {
    fn post<T: serde::Serialize + Send + 'static>(&self, path: &str, body: T) -> Result<meter::Answer, String> {
        let url = format!("{}{path}", self.control.trim_end_matches('/'));
        let asked = async move {
            let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
            let body = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
            let answer = http.post(&url).header("content-type", "application/json").body(body).send().await.map_err(|e| format!("the control plane didn't answer: {e}"))?;
            let status = answer.status();
            let bytes = answer.bytes().await.map_err(|e| format!("the control plane's answer was cut off: {e}"))?;
            if !status.is_success() {
                let said: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
                return Err(format!("the control plane answered {status}: {}", said["message"].as_str().unwrap_or_default()));
            }
            serde_json::from_slice::<meter::Answer>(&bytes).map_err(|e| format!("the control plane's answer isn't one: {e}"))
        };
        thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(asked))
            .join()
            .unwrap_or_else(|_| Err("the meter's thread failed".into()))
    }
}

/// How a hosted pod asks the control plane at `control` whether a ticket
/// is one it made (locked.rs, `Check`): a refusal is the control plane's
/// own word, anything else that it couldn't be asked.
pub fn ticket_check(control: String) -> crate::locked::Check {
    use crate::locked::Unchecked;
    Arc::new(move |ticket: &meter::Ticket| {
        let url = format!("{}{}", control.trim_end_matches('/'), meter::CHECK_PATH);
        let body = serde_json::to_vec(ticket).map_err(|e| Unchecked::Unreached(e.to_string()))?;
        let asked = async move {
            let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(10)).build().map_err(|e| Unchecked::Unreached(e.to_string()))?;
            let answer = http.post(&url).header("content-type", "application/json").body(body).send().await.map_err(|e| Unchecked::Unreached(format!("the control plane didn't answer: {e}")))?;
            let status = answer.status();
            if status == reqwest::StatusCode::FORBIDDEN {
                return Err(Unchecked::Refused);
            }
            let bytes = answer.bytes().await.map_err(|e| Unchecked::Unreached(format!("the control plane's answer was cut off: {e}")))?;
            if !status.is_success() || bytes.len() > 4096 {
                return Err(Unchecked::Unreached(format!("the control plane answered {status}")));
            }
            serde_json::from_slice::<meter::Checked>(&bytes).map_err(|e| Unchecked::Unreached(format!("the control plane's answer isn't one: {e}")))
        };
        thread::spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| Unchecked::Unreached(e.to_string()))?.block_on(asked))
            .join()
            .unwrap_or_else(|_| Err(Unchecked::Unreached("the check's thread failed".into())))
    })
}

impl Metering for ToControl {
    fn open(&self, open: &meter::Open) -> Result<meter::Answer, String> {
        self.post("/meter/open", open.clone())
    }

    fn report(&self, signed: &meter::Signed) -> Result<meter::Answer, String> {
        self.post("/meter", signed.clone())
    }
}

/// Where the session's ticket is put by the unlock (locked.rs) for the
/// meter to open with.
pub type Tickets = Arc<Mutex<Option<meter::Ticket>>>;

/// The credits of this start of the sandbox: what it drew, what it spent,
/// and the key its reports are signed with, made here and never written.
pub struct Meter {
    metering: Arc<dyn Metering>,
    attest: crate::kms::Attest,
    tickets: Tickets,
    every: Duration,
    dry_for: Duration,
    count: Mutex<Count>,
    /// One exchange with the control plane at a time, in order.
    turn: Mutex<()>,
    /// A report on its way in the background.
    sending: Arc<AtomicBool>,
}

#[derive(Default)]
struct Count {
    key: Option<Arc<meter::Key>>,
    ticket: Option<meter::Ticket>,
    seq: u64,
    drawn: f64,
    spent: f64,
    usd: f64,
    models: BTreeMap<String, Spent>,
    /// The account's credits left, as the control plane last said.
    balance: Option<f64>,
    /// What the account was granted in all, as last said.
    granted: f64,
    /// When a draw last brought nothing (DRY_FOR).
    dry: Option<Instant>,
    reported: Option<Instant>,
    /// What was spent in the last minute, for the catalog's cap.
    minute: VecDeque<(Instant, f64)>,
    /// Why the meter couldn't open, and when: tried again after a while.
    failed: Option<(String, Instant)>,
    /// The last report was sent: nothing more is spent.
    closed: bool,
}

impl Count {
    fn left(&self) -> f64 {
        self.drawn - self.spent
    }

    fn this_minute(&mut self) -> f64 {
        while self.minute.front().is_some_and(|(at, _)| at.elapsed() >= Duration::from_secs(60)) {
            self.minute.pop_front();
        }
        self.minute.iter().map(|(_, n)| n).sum()
    }
}

impl Meter {
    pub fn new(metering: Arc<dyn Metering>, attest: crate::kms::Attest, tickets: Tickets) -> Self {
        Self::reporting_every(metering, attest, tickets, EVERY)
    }

    /// A meter that reports `every` so often while it spends (tests: less
    /// than five minutes).
    pub fn reporting_every(metering: Arc<dyn Metering>, attest: crate::kms::Attest, tickets: Tickets, every: Duration) -> Self {
        Self { metering, attest, tickets, every, dry_for: DRY_FOR, count: Mutex::default(), turn: Mutex::new(()), sending: Arc::default() }
    }

    /// A meter whose empty draw holds `dry_for` (tests: none).
    pub fn dry_for(self, dry_for: Duration) -> Self {
        Self { dry_for, ..self }
    }

    /// The account's credits left as last heard, less what was spent since.
    pub fn balance(&self) -> Option<f64> {
        let count = self.count.lock().unwrap();
        count.balance
    }

    /// The balance and what the account was granted in all, once heard:
    /// what settings show (CRED-4).
    pub fn credits(&self) -> Option<(f64, f64)> {
        let count = self.count.lock().unwrap();
        Some((count.balance?, count.granted))
    }

    /// What this sandbox drew and spent so far.
    pub fn drawn_spent(&self) -> (f64, f64) {
        let count = self.count.lock().unwrap();
        (count.drawn, count.spent)
    }

    /// Whether a request may start: the meter open, credits held or drawn
    /// now, and fewer than the catalog's in the last minute. Blocks.
    pub fn spendable(&self, catalog: &Catalog) -> Result<(), String> {
        {
            let mut count = self.count.lock().unwrap();
            if count.closed {
                return Err("The session is ending: ask again in a moment".into());
            }
            if count.this_minute() >= catalog.per_minute {
                return Err("Todayd's credits are being spent fast just now: ask again in a minute".into());
            }
        }
        let _turn = self.turn.lock().unwrap();
        self.open()?;
        let (low, dry, before) = {
            let count = self.count.lock().unwrap();
            (count.left() < LOW, count.dry.is_some_and(|at| at.elapsed() < self.dry_for), count.drawn)
        };
        if low && !dry {
            match self.exchange(true, false) {
                Ok(answer) => {
                    let mut count = self.count.lock().unwrap();
                    count.dry = (answer.drawn <= before).then(Instant::now);
                }
                Err(why) => {
                    eprintln!("No credits drawn: {why}");
                    if self.count.lock().unwrap().left() <= 0.0 {
                        return Err(format!("Todayd's credits couldn't be had: {why}"));
                    }
                }
            }
        }
        if self.count.lock().unwrap().left() <= 0.0 {
            return Err(RUN_OUT.into());
        }
        Ok(())
    }

    /// The meter opened with the session's ticket, if it isn't. Called
    /// with the turn held.
    fn open(&self) -> Result<(), String> {
        {
            let count = self.count.lock().unwrap();
            if count.key.is_some() {
                return Ok(());
            }
            if let Some((why, at)) = &count.failed
                && at.elapsed() < FAILED_FOR
            {
                return Err(why.clone());
            }
        }
        let opened = (|| {
            let ticket = self.tickets.lock().unwrap().clone().ok_or("Todayd's credits couldn't be had: this device didn't bring the session's ticket (update the app)")?;
            let nonce = todayd_core::attest::from_hex(&ticket.ticket).ok_or("Todayd's credits couldn't be had: the session's ticket isn't one")?;
            let key = meter::Key::new()?;
            let bound = crate::nsm::Bound { nonce: Some(nonce), public_key: Some(key.public()), user_data: Some(meter::bound(&ticket.pod, &ticket.boot)) };
            let document = (self.attest)(&bound).map_err(|e| format!("Todayd's credits couldn't be had: the sandbox couldn't attest ({e})"))?;
            let open = meter::Open { pod: ticket.pod.clone(), boot: ticket.boot.clone(), document: todayd_core::attest::hex(&document) };
            let answer = self.metering.open(&open).map_err(|why| format!("Todayd's credits couldn't be had: {why}"))?;
            Ok::<_, String>((key, ticket, answer))
        })();
        let mut count = self.count.lock().unwrap();
        match opened {
            Ok((key, ticket, answer)) => {
                count.key = Some(Arc::new(key));
                count.ticket = Some(ticket);
                count.drawn = answer.drawn;
                count.balance = Some(answer.balance);
                count.granted = answer.granted;
                count.failed = None;
                Ok(())
            }
            Err(why) => {
                eprintln!("{why}");
                count.failed = Some((why.clone(), Instant::now()));
                Err(why)
            }
        }
    }

    /// A report sent, asking for a block if `draw`, the last if `last`:
    /// the totals so far, numbered one more. Called with the turn held.
    fn exchange(&self, draw: bool, last: bool) -> Result<meter::Answer, String> {
        let (key, signed) = {
            let mut count = self.count.lock().unwrap();
            let (Some(key), Some(ticket)) = (count.key.clone(), count.ticket.clone()) else { return Err("the meter isn't open".into()) };
            count.seq += 1;
            let report = meter::Report { pod: ticket.pod, boot: ticket.boot, seq: count.seq, spent: count.spent, usd: count.usd, models: count.models.clone(), draw, last };
            (key.clone(), key.sign(&report))
        };
        drop(key);
        let answer = self.metering.report(&signed)?;
        let mut count = self.count.lock().unwrap();
        count.drawn = count.drawn.max(answer.drawn);
        count.balance = Some(answer.balance);
        count.granted = answer.granted;
        count.reported = Some(Instant::now());
        if last {
            count.closed = true;
        }
        Ok(answer)
    }

    /// `credits` (`usd` at list price) spent on `model`, or a search: a
    /// report sent in the background if the last is `every` old.
    pub fn charge(self: &Arc<Self>, model: &str, credits: f64, usd: f64) {
        let due = {
            let mut count = self.count.lock().unwrap();
            count.spent += credits;
            count.usd += usd;
            let of = count.models.entry(model.to_owned()).or_default();
            of.credits += credits;
            of.usd += usd;
            count.minute.push_back((Instant::now(), credits));
            if let Some(balance) = &mut count.balance {
                *balance -= credits;
            }
            count.key.is_some() && !count.closed && count.reported.is_none_or(|at| at.elapsed() >= self.every)
        };
        if due && !self.sending.swap(true, Ordering::SeqCst) {
            let meter = self.clone();
            thread::spawn(move || {
                {
                    let _turn = meter.turn.lock().unwrap();
                    if let Err(why) = meter.exchange(false, false) {
                        eprintln!("Todayd's credits weren't reported: {why}");
                    }
                }
                meter.sending.store(false, Ordering::SeqCst);
            });
        }
    }

    /// The session's last report: the meter closes, and what was drawn
    /// and not spent goes back. Blocks; nothing is spent after it.
    pub fn finish(&self) {
        let _turn = self.turn.lock().unwrap();
        if self.count.lock().unwrap().key.is_none() {
            return;
        }
        match self.exchange(false, true) {
            Ok(answer) => eprintln!("Todayd's credits reported at the session's end: {:.0} left", answer.balance),
            Err(why) => eprintln!("Todayd's credits weren't reported at the session's end: {why}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct Counting {
        asked: AtomicUsize,
        fail: bool,
    }

    impl Release for Counting {
        fn release(&self, provider: &str) -> Result<Secret, String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if self.fail { Err("KMS said no".into()) } else { Ok(Secret::new(format!("{provider}-key"))) }
        }
    }

    #[test]
    fn a_key_is_released_once_and_held() {
        let release = Arc::new(Counting { asked: AtomicUsize::new(0), fail: false });
        let service = Service::new(release.clone(), first());
        assert_eq!(service.key("anthropic").unwrap().text(), "anthropic-key");
        assert_eq!(service.key("anthropic").unwrap().text(), "anthropic-key");
        assert_eq!(service.key("brave").unwrap().text(), "brave-key");
        assert_eq!(release.asked.load(Ordering::SeqCst), 2);
        service.forget();
        service.key("anthropic").unwrap();
        assert_eq!(release.asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_failure_is_said_and_not_asked_again_at_once() {
        let release = Arc::new(Counting { asked: AtomicUsize::new(0), fail: true });
        let service = Service::new(release.clone(), first());
        assert_eq!(service.key("google").unwrap_err(), "KMS said no");
        assert_eq!(service.key("google").unwrap_err(), "KMS said no");
        assert_eq!(release.asked.load(Ordering::SeqCst), 1);
    }

    fn first() -> Catalogs {
        Arc::new(|| Ok(Catalog::first()))
    }

    #[test]
    fn the_catalog_is_had_once_and_one_that_doesnt_hold_is_refused() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let service = Service::new(Arc::new(Counting { asked: AtomicUsize::new(0), fail: false }), Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Catalog::first())
        }));
        assert!(service.catalog_held().is_none());
        assert_eq!(service.catalog().unwrap().defaults.answer, "gemini-helium");
        service.catalog().unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let wrong = Service::new(Arc::new(Counting { asked: AtomicUsize::new(0), fail: false }), Arc::new(|| Ok(Catalog { credit: 0.0, ..Catalog::first() })));
        assert_eq!(wrong.catalog().unwrap_err(), "A credit is worth more than nothing");
        assert_eq!(wrong.catalog_held().unwrap().unwrap_err(), "A credit is worth more than nothing");
    }

    /// The key in KMS now, as `service-keys.sh put` leaves it, counting releases.
    struct InKms {
        now: Mutex<String>,
        asked: AtomicUsize,
    }

    impl Release for InKms {
        fn release(&self, _: &str) -> Result<Secret, String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            Ok(Secret::new(self.now.lock().unwrap().clone()))
        }
    }

    #[test]
    fn a_key_refused_is_released_again_once_and_never_the_same_one_twice() {
        let kms = Arc::new(InKms { now: Mutex::new("old".into()), asked: AtomicUsize::new(0) });
        let service = Service::new(kms.clone(), first());
        assert_eq!(service.key("anthropic").unwrap().text(), "old");
        // Replaced in KMS: still the old one held until it is refused.
        *kms.now.lock().unwrap() = "new".into();
        assert_eq!(service.key("anthropic").unwrap().text(), "old");
        assert_eq!(service.renewed("anthropic", "old").unwrap().text(), "new");
        assert_eq!(service.key("anthropic").unwrap().text(), "new");
        // A run that failed with the old one too takes the new one held.
        assert_eq!(service.renewed("anthropic", "old").unwrap().text(), "new");
        assert_eq!(kms.asked.load(Ordering::SeqCst), 2);
        // The new one refused with nothing newer in KMS: no other, and KMS
        // isn't asked again for a minute.
        assert!(service.renewed("anthropic", "new").is_none());
        assert!(service.renewed("anthropic", "new").is_none());
        assert_eq!(kms.asked.load(Ordering::SeqCst), 3);
        // An unlock forgets them: the next run releases again.
        *kms.now.lock().unwrap() = "newer".into();
        service.forget();
        assert_eq!(service.key("anthropic").unwrap().text(), "newer");
        assert_eq!(kms.asked.load(Ordering::SeqCst), 4);
    }

    /// The control plane's meter, answering every draw with another block.
    struct Blocks;

    impl Metering for Blocks {
        fn open(&self, _: &meter::Open) -> Result<meter::Answer, String> {
            Ok(meter::Answer { drawn: 0.0, balance: 100.0, granted: 100.0 })
        }

        fn report(&self, signed: &meter::Signed) -> Result<meter::Answer, String> {
            let report: meter::Report = serde_json::from_str(&signed.report).unwrap();
            Ok(meter::Answer { drawn: if report.draw { report.spent + meter::BLOCK } else { meter::BLOCK }, balance: 100.0 - report.spent, granted: 100.0 })
        }
    }

    /// The control plane's meter with nothing granted: every draw brings none.
    #[derive(Default)]
    struct Dry {
        reports: AtomicUsize,
    }

    impl Metering for Dry {
        fn open(&self, _: &meter::Open) -> Result<meter::Answer, String> {
            Ok(meter::Answer { drawn: 0.0, balance: 0.0, granted: 100.0 })
        }

        fn report(&self, _: &meter::Signed) -> Result<meter::Answer, String> {
            self.reports.fetch_add(1, Ordering::SeqCst);
            Ok(meter::Answer { drawn: 0.0, balance: 0.0, granted: 100.0 })
        }
    }

    #[test]
    fn at_zero_the_control_plane_isnt_asked_again_at_once() {
        let dry = Arc::new(Dry::default());
        let ticket = meter::Ticket { pod: "quiet-otter".into(), boot: "b1".into(), ticket: "00".repeat(32) };
        let meter = Meter::new(dry.clone(), Arc::new(|_: &crate::nsm::Bound| Ok(b"a document".to_vec())), Arc::new(Mutex::new(Some(ticket))));
        let catalog = Catalog::first();
        assert_eq!(meter.spendable(&catalog).unwrap_err(), RUN_OUT);
        assert_eq!(meter.spendable(&catalog).unwrap_err(), RUN_OUT);
        assert_eq!(dry.reports.load(Ordering::SeqCst), 1);
        assert_eq!(meter.credits(), Some((0.0, 100.0)));
        // Once it has held, the next request asks again.
        let meter = meter.dry_for(Duration::ZERO);
        meter.spendable(&catalog).unwrap_err();
        assert_eq!(dry.reports.load(Ordering::SeqCst), 2);
    }

    fn meter_with(ticket: Option<meter::Ticket>) -> Arc<Meter> {
        Arc::new(Meter::reporting_every(Arc::new(Blocks), Arc::new(|_: &crate::nsm::Bound| Ok(b"a document".to_vec())), Arc::new(Mutex::new(ticket)), Duration::from_secs(3600)))
    }

    #[test]
    fn a_minute_past_the_catalogs_waits_and_no_ticket_is_said() {
        let catalog = Catalog { per_minute: 1.0, ..Catalog::first() };
        let none = meter_with(None);
        assert_eq!(none.spendable(&catalog).unwrap_err(), "Todayd's credits couldn't be had: this device didn't bring the session's ticket (update the app)");
        let meter = meter_with(Some(meter::Ticket { pod: "quiet-otter".into(), boot: "b1".into(), ticket: "00".repeat(32) }));
        meter.spendable(&catalog).unwrap();
        meter.charge("claude-haiku-5-5", 0.6, 0.06);
        meter.spendable(&catalog).unwrap();
        meter.charge("claude-haiku-5-5", 0.6, 0.06);
        assert_eq!(meter.spendable(&catalog).unwrap_err(), "Todayd's credits are being spent fast just now: ask again in a minute");
        // The session's end: nothing more is spent.
        meter.finish();
        assert_eq!(meter.spendable(&Catalog::first()).unwrap_err(), "The session is ending: ask again in a moment");
    }

    #[test]
    fn a_key_is_never_printed() {
        assert_eq!(format!("{:?}", Secret::new("sk-ant-secret".into())), "Secret(…)");
    }
}
