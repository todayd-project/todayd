//! The pod: one user's small service, run on a machine they own, that will
//! keep their devices in step (docs/epics/done/pod-sync.md, docs/areas/pod.md).
//! It keeps a journals folder, one folder of plain `.md` files per journal,
//! and apart from it a data folder with its own files (devices, the list of
//! journals, each journal's index and history).

use todayd_pod::{
    devices,
    durable::{
        Durable, Mode,
        objects::Objects,
        s3::{self, S3},
        seal::Keys,
    },
    journals, locked, netcheck, pairing, server, storage, tls,
};

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use clap::{Parser, Subcommand};
use todayd_core::{attest::unlock::Place, settings};

#[derive(Parser)]
#[command(name = "todayd-pod", version, about = "Todayd's pod: keeps your devices in step")]
struct Cli {
    /// The journals folder, one subfolder per journal; created if missing.
    #[arg(long = "journals", alias = "journal", env = "TODAYD_JOURNAL", default_value = "/journal", global = true)]
    journals: PathBuf,
    /// The pod's own folder: device tokens, the list of journals, and each
    /// journal's index and history. Keep it out of the journals folder.
    #[arg(long, env = "TODAYD_DATA", default_value = "/data", global = true)]
    data: PathBuf,
    #[command(subcommand)]
    command: Command,
}

/// Where a pod with no disk of its own keeps everything (docs/areas/private-pod.md,
/// The data): an S3 bucket, read with `AWS_ACCESS_KEY_ID` and
/// `AWS_SECRET_ACCESS_KEY`. Without a bucket the pod keeps its folders, as
/// it always did.
#[derive(clap::Args)]
struct KeptIn {
    /// The bucket.
    #[arg(long = "store-bucket", env = "TODAYD_STORE_BUCKET")]
    bucket: Option<String>,
    #[arg(long = "store-region", env = "TODAYD_STORE_REGION", default_value = "ap-northeast-2")]
    region: String,
    /// The pod's place in the bucket.
    #[arg(long = "store-prefix", env = "TODAYD_STORE_PREFIX", default_value = "todayd")]
    prefix: String,
    /// A stand-in for S3 at this address, the bucket in the path.
    #[arg(long = "store-endpoint", env = "TODAYD_STORE_ENDPOINT")]
    endpoint: Option<String>,
    /// The customer's key: 32 bytes, or 64 hex digits.
    #[arg(long = "store-key-file", env = "TODAYD_STORE_KEY_FILE")]
    key_file: Option<PathBuf>,
    /// How a journal first kept in this run is kept: `encrypted`, or
    /// `plain`, which has to be said outright and is the only way without
    /// a key. A journal kept before stays as it was.
    #[arg(long = "store-new", env = "TODAYD_STORE_NEW", default_value = "encrypted")]
    new: String,
}

impl KeptIn {
    /// The lasting copy, with the pod's other files brought back into `data`.
    fn open(self, data: &std::path::Path) -> std::io::Result<Option<Arc<Durable>>> {
        let Some(bucket) = self.bucket else {
            return Ok(None);
        };
        let new = match self.new.as_str() {
            "encrypted" => Mode::Encrypted,
            "plain" => Mode::Plain,
            other => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("--store-new is encrypted or plain, not {other}"))),
        };
        let keys = self.key_file.as_deref().map(Keys::read).transpose()?;
        let s3 = S3::new(s3::Config::from_env(bucket.clone(), self.region, self.endpoint)?)?;
        let started = std::time::Instant::now();
        let durable = Arc::new(Durable::new(Arc::new(s3), &self.prefix, keys, new, data)?);
        let files = durable.start()?;
        eprintln!("Kept in the bucket {bucket} under {}; {files} of the pod's files read from it in {} ms", self.prefix, started.elapsed().as_millis());
        Ok(Some(durable))
    }
}

#[derive(Subcommand)]
enum Command {
    /// Runs the pod's HTTP server.
    Serve {
        /// The address to listen on. Use a reverse proxy or a private network
        /// for TLS (docs/areas/pod.md).
        #[arg(long, env = "TODAYD_LISTEN", default_value = "127.0.0.1:7531")]
        listen: SocketAddr,
        /// The embedding model's server, for search by meaning (an
        /// OpenAI-style `/v1/embeddings` at this base address); without
        /// it, search is by words only.
        #[arg(long, env = "TODAYD_EMBED_URL")]
        embed_url: Option<String>,
        /// The model it runs, by its profile's id.
        #[arg(long, env = "TODAYD_EMBED_MODEL", default_value = todayd_core::search::meaning::DEFAULT_MODEL)]
        embed_model: String,
        /// As a private pod (docs/areas/private-pod.md): serves the API
        /// here over TLS that ends in the pod, with a key made at this
        /// start, and answers only `/health` on `listen`.
        #[arg(long, env = "TODAYD_TLS_LISTEN")]
        tls_listen: Option<SocketAddr>,
        /// Starts locked, with nothing of its owner's: it serves nothing
        /// until a client that has checked it hands it its key, its bucket
        /// and the bucket's credentials (`todayd-pod unlock`). For a
        /// private pod's sandbox, whose image and command line are the
        /// same for everyone. No `--store-bucket` with it: the bucket
        /// comes with the unlock.
        #[arg(long, env = "TODAYD_LOCKED")]
        locked: bool,
        #[command(flatten)]
        store: KeptIn,
    },
    /// Checks a locked private pod as `attest` does, then hands it what it
    /// needs to serve: the key, the bucket with its credentials (from
    /// `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`),
    /// the last rev seen of each journal, and the time zone. Run again on a
    /// pod already unlocked, it replaces the credentials.
    Unlock {
        /// `https://<pod>.<domain>[:port]`.
        url: String,
        /// Where to connect in place of what the name resolves to.
        #[arg(long)]
        address: Option<SocketAddr>,
        /// A good image's hash (PCR0), in hex; may be given several times.
        #[arg(long = "image", required = true)]
        images: Vec<String>,
        /// The devices present at boot (PCR5), in hex.
        #[arg(long)]
        devices: String,
        /// The key: a file of 32 bytes or 64 hex digits.
        #[arg(long = "key-file", conflicts_with = "plain")]
        key_file: Option<PathBuf>,
        /// Keep the journals unencrypted, said outright.
        #[arg(long)]
        plain: bool,
        #[arg(long = "store-bucket", env = "TODAYD_STORE_BUCKET")]
        bucket: String,
        #[arg(long = "store-region", env = "TODAYD_STORE_REGION", default_value = "ap-northeast-2")]
        region: String,
        #[arg(long = "store-prefix", env = "TODAYD_STORE_PREFIX", default_value = "todayd")]
        prefix: String,
        /// The last rev seen of a journal, as `<id>=<rev>`: the pod refuses
        /// a copy behind it. May be given several times.
        #[arg(long = "seen")]
        seen: Vec<String>,
        /// A file that remembers them from one unlock to the next: read
        /// before, and written with what the pod then serves.
        #[arg(long = "seen-file")]
        seen_file: Option<PathBuf>,
        /// The pod's time zone (`Asia/Seoul`); this computer's if not given.
        #[arg(long)]
        tz: Option<String>,
    },
    /// Checks what a private pod is, as an app does before it trusts one
    /// (docs/areas/private-pod.md): connects, asks for its attestation
    /// document and holds it against the image and devices given. Without
    /// them, shows what the pod claims, unchecked, to learn a new image's
    /// values.
    Attest {
        /// `https://<pod>.<domain>[:port]`: the name's first label is the
        /// pod its host routes to.
        url: String,
        /// Where to connect in place of what the name resolves to.
        #[arg(long)]
        address: Option<SocketAddr>,
        /// A good image's hash (PCR0), in hex; may be given several times.
        #[arg(long = "image")]
        images: Vec<String>,
        /// The devices present at boot (PCR5), in hex.
        #[arg(long)]
        devices: Option<String>,
    },
    /// A hosted pod's account, as an app has it (docs/epics/beta-path.md):
    /// made at the control plane from an invitation's code, and its pod
    /// opened as a device does. To try a deployed path without an app.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Checks that a pod is answering on `listen`; for Docker's health check.
    Health {
        #[arg(long, env = "TODAYD_LISTEN", default_value = "127.0.0.1:7531")]
        listen: SocketAddr,
    },
    /// Manages the devices allowed in, one token each.
    #[command(subcommand)]
    Token(Token),
    /// Makes a code a new device pairs with (with the pod's address), good
    /// for 10 minutes and once.
    Pair,
    /// Manages the journals the pod keeps.
    #[command(subcommand)]
    Journal(JournalCommand),
    /// Keeps a journal in a storage of your choice as well as on the pod.
    #[command(subcommand)]
    Storage(StorageCommand),
    /// Checks what code in the pod can reach: the internet, and not the
    /// host, private addresses or the tailnet. For a hosted pod's guest
    /// (`nitro-pod check`).
    CheckNetwork,
    /// Checks what the agent's Python can reach where this pod runs: not
    /// the journals, the pod's data, the network or another process. For a
    /// private pod's guest (`nitro-pod check <pod> python`).
    CheckPython,
    /// Asks a model again for a change to a note's document, from the
    /// prompts log, with the prompt as it is now; writes nothing to a
    /// journal, and says what the model's operations did. Costs a call or two.
    ReplayDraft {
        /// The call's run, as in `usage.jsonl` and the prompts log.
        run: String,
        /// A file to write the document after the operations to.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Reads a PDF from its input and writes its text: run by the pod
    /// itself, for the agent's fetch_page (agent/web.rs).
    #[command(hide = true)]
    PdfText,
    /// Reads a page's HTML from its input and writes its article as JSON:
    /// run by the pod itself, for the reader (agent/reader.rs).
    #[command(hide = true)]
    ArticleText {
        /// The address the page was served from.
        at: String,
    },
}

#[derive(Subcommand)]
enum AccountCommand {
    /// Makes an account from an invitation's code: the control plane gives
    /// the pod its name (two words), and is sent only the public half of
    /// the key made from the password. Writes the device's folder, for
    /// `account open --first`.
    Make {
        /// The control plane, `https://api.<domain>`.
        #[arg(long, env = "TODAYD_CONTROL")]
        control: String,
        /// What the pods' names end in; the control plane's own domain if
        /// not given (`api.todayd.app`: `todayd.app`).
        #[arg(long)]
        domain: Option<String>,
        /// The invitation's code (`todayd-control code`).
        #[arg(long)]
        code: String,
        /// A file with the password on its first line. There is no reset.
        #[arg(long = "password-file")]
        password_file: PathBuf,
        /// A good image's hash (PCR0), in hex; may be given several times.
        #[arg(long = "image", required = true)]
        images: Vec<String>,
        /// The devices present at boot (PCR5), in hex.
        #[arg(long)]
        devices: String,
        /// This device's folder, made if it isn't there: the pod's file,
        /// then this device's token and what it saw.
        #[arg(long)]
        dir: PathBuf,
    },
    /// Opens the account's pod as a device does: a signed ask to the
    /// control plane, which starts the sandbox if none runs; the sandbox
    /// checked through the front by its name; unlocked with the password;
    /// this device paired. Then lists its journals.
    Open {
        /// The device's folder, as `account make` wrote it.
        #[arg(long)]
        dir: PathBuf,
        #[arg(long = "password-file")]
        password_file: PathBuf,
        /// The pod's first unlock: its keyring is made with this password.
        #[arg(long)]
        first: bool,
        /// The name this device pairs under.
        #[arg(long, default_value = "todayd-pod")]
        device: String,
    },
}

#[derive(Subcommand)]
enum StorageCommand {
    /// Connects a journal to a storage. The running pod copies it there
    /// within seconds, then keeps the two in step.
    Connect {
        /// The journal, by its id or name.
        journal: String,
        #[command(subcommand)]
        backend: BackendArg,
        /// Write the pod's changes to the storage once the journal has been
        /// quiet this many minutes.
        #[arg(long, default_value_t = storage::QUIET, global = true)]
        quiet: u64,
        /// And at most this many minutes after the first change not yet
        /// written, while it keeps changing.
        #[arg(long, default_value_t = storage::MAX_WAIT, global = true)]
        max_wait: u64,
    },
    /// Checks the pod can read and write a journal's storage (for a git
    /// repo: the deploy key works, with write access, and the repo is
    /// private). The running pod then syncs at once.
    Check { journal: String },
    /// Shows where a journal is kept and how its last sync went.
    Status { journal: String },
    /// Stops keeping a journal in its storage. The files there stay.
    Disconnect { journal: String },
    /// Makes a journal on this pod from the one kept in a storage (a pod
    /// replaced or wiped), with the same id, and keeps it there. For a git
    /// repo, run it again once its key is added.
    Restore {
        #[command(subcommand)]
        backend: BackendArg,
    },
}

#[derive(Subcommand)]
enum BackendArg {
    /// A folder on this machine (in Docker: a mounted volume), made if
    /// missing. Not inside the journals or data folder.
    Folder { path: PathBuf },
    /// A private git repo, by its SSH address (git@github.com:me/journal.git).
    /// Prints a key to add to the repo as a deploy key with write access.
    Git {
        url: String,
        #[arg(long, default_value = "main")]
        branch: String,
    },
}

#[derive(Subcommand)]
enum JournalCommand {
    /// Makes a new journal.
    Add { name: String },
    /// Lists the journals, with their ids and folders.
    List,
    /// Takes a journal off the pod. Its folder and data are kept in
    /// `.removed/` until you delete them.
    Remove { id: String },
}

#[derive(Subcommand)]
enum Token {
    /// Makes a token for a new device and prints it. It is shown only once.
    Add { name: String },
    /// Lists the devices that have a token.
    List,
    /// Removes a device; its token stops working at once.
    Remove { name: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Serve { listen, embed_url, embed_model, tls_listen, locked, store } => serve(cli.journals, cli.data, listen, tls_listen, embed_url.map(|url| (url, embed_model)), locked, store),
        Command::Unlock { url, address, images, devices, key_file, plain, bucket, region, prefix, seen, seen_file, tz } => {
            unlock(&url, address, &images, &devices, key_file.as_deref(), plain, Place { bucket, region, prefix, room: None }, &seen, seen_file.as_deref(), tz)
        }
        Command::Account(command) => account(command),
        Command::Health { listen } => health(listen),
        Command::Attest { url, address, images, devices } => attest(&url, address, &images, devices.as_deref()),
        Command::Token(Token::Add { name }) => devices::add(&cli.data, &name).map(|token| {
            println!("Token for {}:\n\n  {token}\n\nEnter it in the device's settings. It is not shown again.", name.trim());
        }),
        Command::Token(Token::List) => devices::list(&cli.data).map(|list| {
            if list.is_empty() {
                println!("No devices. Add one with: todayd-pod token add <name>");
            }
            list.iter().for_each(|d| println!("{}\t(added {})", d.name, d.created));
        }),
        Command::Token(Token::Remove { name }) => devices::remove(&cli.data, &name).and_then(|found| {
            if found {
                println!("Removed {name}.");
                Ok(())
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("No device named {name}")))
            }
        }),
        Command::Pair => pairing::create(&cli.data).map(|code| {
            println!("Pairing code:\n\n  {code}\n\nEnter it with the pod's address on the new device within {} minutes.", pairing::VALID_FOR.as_secs() / 60);
        }),
        Command::Journal(command) => journal(&cli.journals, &cli.data, command),
        Command::Storage(command) => storage_command(&cli.journals, &cli.data, command),
        Command::CheckNetwork => netcheck::run(),
        Command::CheckPython => todayd_pod::agent::tools::python::check_reach(&cli.journals, &cli.data),
        Command::ReplayDraft { run, out } => replay_draft(&cli.data, &cli.journals, &run, out.as_deref()),
        Command::PdfText => todayd_pod::agent::web::pdf_text_from_stdin(),
        Command::ArticleText { at } => todayd_pod::agent::reader::article_from_stdin(&at),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("todayd-pod: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `replay-draft`: one change to a note's document asked of the model again.
fn replay_draft(data: &std::path::Path, journals: &std::path::Path, run: &str, out: Option<&std::path::Path>) -> std::io::Result<()> {
    let agent = todayd_pod::agent::Agent::new(data, todayd_pod::agent::model::ANTHROPIC_URL);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let logs = todayd_pod::agent::records::prompt_files(data, journals);
    let said = runtime.block_on(todayd_pod::agent::notes::replay(&agent, &logs, run, out)).map_err(std::io::Error::other)?;
    println!("{said}");
    Ok(())
}

/// The journals and data folders, made if missing, as full paths; the data
/// folder must not be inside the journals folder.
fn folders(journals: &std::path::Path, data: &std::path::Path) -> std::io::Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(journals)?;
    std::fs::create_dir_all(data)?;
    let (journals, data) = (std::fs::canonicalize(journals)?, std::fs::canonicalize(data)?);
    if data.starts_with(&journals) {
        return Err(std::io::Error::other("The data folder must not be inside the journals folder: tokens would travel with the notes"));
    }
    Ok((journals, data))
}

/// What runs beside each journal of a pod that serves.
const BACKGROUND: server::Background = server::Background { watch: true, thin: true, storage: Some(server::StorageTimes { tick: Duration::from_secs(10), check: Duration::from_secs(5 * 60) }), agent: true, subtitles: true, memories: true, summaries: true, routing: false, proposing: true };

/// A pod that serves, or one still locked, which becomes one.
#[derive(Clone)]
enum Serving {
    Pod(Arc<server::Pod>),
    Locked(Arc<locked::Gate>),
}

impl Serving {
    fn router(&self) -> axum::Router {
        match self {
            Serving::Pod(pod) => server::router(pod.clone()),
            Serving::Locked(gate) => locked::router(gate.clone()),
        }
    }

    fn pod(&self) -> Option<Arc<server::Pod>> {
        match self {
            Serving::Pod(pod) => Some(pod.clone()),
            Serving::Locked(gate) => gate.pod(),
        }
    }
}

fn serve(journals: PathBuf, data: PathBuf, listen: SocketAddr, tls_listen: Option<SocketAddr>, embed: Option<(String, String)>, locked: bool, store: KeptIn) -> std::io::Result<()> {
    let embed = embed
        .map(|(url, model)| todayd_core::search::meaning::profile(&model).map(|profile| (url, profile)))
        .transpose()
        .map_err(|e| std::io::Error::other(e.message))?;
    let (journals, data) = folders(&journals, &data)?;
    // What it answers without a token, held to so many a minute: in a
    // sandbox, from the measured image's environment (limit.rs).
    let doors = todayd_pod::limit::DoorLimits::from_env().map_err(|why| std::io::Error::new(std::io::ErrorKind::InvalidInput, why))?;
    if locked && (store.bucket.is_some() || store.key_file.is_some()) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "A locked pod is handed its bucket and its key when it is unlocked: start it without --store-bucket and --store-key-file"));
    }
    let endpoint = store.endpoint.clone();
    // The pod's files back from its lasting copy, before anything reads them.
    let durable = if locked { None } else { store.open(&data)? };
    // A first code in the log, so a pod nobody can run commands in (a
    // hosted pod's microVM, docs/epics/hosted-pod.md Q5) can be paired. A
    // locked pod gives its first code to whoever unlocks it.
    if !locked && devices::list(&data)?.is_empty() {
        let code = pairing::create(&data)?;
        eprintln!(
            "No devices yet. Pairing code for the first one, good for {} minutes: {code} (or make a token with `todayd-pod token add <name>`)",
            pairing::VALID_FOR.as_secs() / 60
        );
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(listen).await?;
        eprintln!("todayd-pod {} on {listen}, journals in {}", env!("CARGO_PKG_VERSION"), journals.display());
        let identity = tls_listen.map(|_| tls::identity()).transpose()?;
        let certificate_hash = identity.as_ref().map(|identity| identity.certificate_hash);
        // Whether the pod is in use, for its host; from the start, so a
        // locked pod nobody unlocks is ended too.
        let activity = todayd_pod::activity::Activity::new();
        // The bucket a locked pod was handed, for Todayd's keys (kms.rs):
        // offered only where the image says so and the pod can attest, so
        // a pod of my own only ever uses my keys (docs/epics/beta-credits.md).
        let bucket: Arc<std::sync::Mutex<Option<(Arc<S3>, String)>>> = Arc::default();
        // With them, Todayd's catalog of credits from the control plane the
        // image names (CRED-2): never one a device gives.
        let control = std::env::var("TODAYD_CONTROL").ok().filter(|c| c.starts_with("https://"));
        let service_keys = locked && std::env::var("TODAYD_SERVICE_KEYS").is_ok_and(|v| v == "kms") && todayd_pod::nsm::available() && control.is_some();
        // A hosted pod: locked, in a sandbox that can attest, of an image that
        // names Todayd's control plane. It answers only who brings the ticket
        // of its session (locked.rs, `with_ticket_check`).
        let hosted = locked && todayd_pod::nsm::available() && control.is_some();
        // The session's ticket, from the unlock, for the meter of Todayd's credits (CRED-3).
        let tickets: todayd_pod::agent::service::Tickets = Arc::default();
        // The pod, on its lasting copy if it has one.
        let build = {
            let (journals, data, activity, bucket, control, tickets) = (journals.clone(), data.clone(), activity.clone(), bucket.clone(), control.clone(), tickets.clone());
            move |durable: Option<Arc<Durable>>| -> std::io::Result<server::Pod> {
                let mut pod = match durable {
                    Some(durable) => server::Pod::kept(journals.clone(), data.clone(), durable)?,
                    None => server::Pod::new(journals.clone(), data.clone())?,
                }
                .with_activity(activity.clone())
                .with_door_limits(doors);
                // A hosted pod's pairing tells its owner's devices by the session's ticket.
                if hosted {
                    pod = pod.with_session_ticket(tickets.clone());
                }
                // Notes shared on the web go through the control plane the
                // image names, as the catalog comes from it (docs/epics/share-note.md).
                if let Some(control) = &control {
                    pod = pod.with_shares(todayd_pod::shares::At::new(control));
                }
                if let Some((url, profile)) = &embed {
                    eprintln!("Search by meaning with {} at {url}", profile.id);
                    let wake = std::env::var_os("TODAYD_EMBED_WAKE").map(std::path::PathBuf::from);
                    pod = pod.with_embedder(Arc::new(todayd_pod::meaning::Server::new(url, profile).waking(wake)));
                }
                if let Some(hash) = certificate_hash {
                    pod = pod.with_certificate(hash);
                }
                if service_keys && let Some((s3, region)) = bucket.lock().unwrap().clone() && let Some(control) = &control {
                    let current = s3.clone();
                    let kms = todayd_pod::kms::Kms { objects: s3, region, credentials: Arc::new(move || current.credentials()), attest: Arc::new(todayd_pod::nsm::attestation), endpoint: None };
                    pod.agent.offer_service(Arc::new(kms), todayd_pod::agent::service::from_control(control.clone()));
                    let metering = Arc::new(todayd_pod::agent::service::ToControl { control: control.clone() });
                    pod.agent.count_credits(Arc::new(todayd_pod::agent::service::Meter::new(metering, Arc::new(todayd_pod::nsm::attestation), tickets.clone())));
                    eprintln!("Todayd's keys are offered, released by KMS when first needed, at the prices of {control}/catalog, on credits drawn there");
                }
                Ok(pod)
            }
        };
        let serving = if locked {
            let reads = endpoint.clone();
            let open: locked::Open = Box::new(move |place, credentials| {
                let s3 = Arc::new(S3::new(s3::Config { bucket: place.bucket.clone(), region: place.region.clone(), endpoint: endpoint.clone(), credentials })?);
                *bucket.lock().unwrap() = Some((s3.clone(), place.region.clone()));
                let renewed = s3.clone();
                Ok((s3 as Arc<dyn Objects>, Box::new(move |credentials| renewed.renew(credentials)) as locked::Renew))
            });
            // For `/keyring`: the same store opened, and nothing kept of it (`Gate::with_reader`).
            let reader: locked::Open = Box::new(move |place, credentials| {
                let s3 = Arc::new(S3::new(s3::Config { bucket: place.bucket.clone(), region: place.region.clone(), endpoint: reads.clone(), credentials })?);
                let renewed = s3.clone();
                Ok((s3 as Arc<dyn Objects>, Box::new(move |credentials| renewed.renew(credentials)) as locked::Renew))
            });
            let mut gate = locked::Gate::new(&journals, &data, open, Box::new(move |durable| build(Some(durable))), Some(BACKGROUND)).with_reader(reader).with_door_limits(doors).with_tickets(tickets.clone());
            if hosted && let Some(control) = &control {
                gate = gate.with_ticket_check(todayd_pod::agent::service::ticket_check(control.clone()));
            }
            if let Some(hash) = certificate_hash {
                gate = gate.with_certificate(hash);
            }
            eprintln!("Locked: nothing is served until the pod is handed its key (`todayd-pod unlock`).");
            Serving::Locked(Arc::new(gate))
        } else {
            let pod = Arc::new(build(durable)?);
            if pod.journals().is_empty() {
                eprintln!("No journals yet: a device makes one when it connects, or run `todayd-pod journal add <name>`.");
            }
            pod.run_in_background(BACKGROUND);
            Serving::Pod(pod)
        };
        match (tls_listen, identity) {
            (Some(tls_listen), Some(identity)) => {
                eprintln!("The API over TLS on {tls_listen}; only /health, /activity and /stop on {listen}, for the host");
                let handle = axum_server::Handle::new();
                let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
                let stopping = handle.clone();
                let asked = activity.clone();
                tokio::spawn(async move {
                    tokio::select! {
                        () = shutdown() => {}
                        // The host's stop (activity.rs): the apps are told
                        // the session ended before the connections close.
                        () = asked.stopped() => tokio::time::sleep(Duration::from_millis(300)).await,
                    }
                    stopping.graceful_shutdown(Some(Duration::from_secs(3)));
                    let _ = stop.send(());
                });
                let config = axum_server::tls_rustls::RustlsConfig::from_config(identity.config);
                let api = axum_server::bind_rustls(tls_listen, config).handle(handle).serve(serving.router().into_make_service());
                let sizes = serving.clone();
                let readings = todayd_pod::readings::Source::new(Arc::new(move || sizes.pod().map(|pod| pod.folder_sizes()).unwrap_or_default()));
                let health = axum::serve(listener, server::plain_with(activity.clone(), readings)).with_graceful_shutdown(async move {
                    let _ = stopped.await;
                });
                tokio::try_join!(api, async move { health.await })?;
            }
            _ => axum::serve(listener, serving.router()).with_graceful_shutdown(shutdown()).await?,
        }
        if let Some(pod) = serving.pod() {
            pod.end().await;
        }
        if activity.is_stopping() {
            eprintln!("Stopped at the host's word: the session ended, its files kept");
        }
        Ok(())
    })
}

/// This computer's time zone by its name, from `TZ` or where
/// `/etc/localtime` points.
fn local_zone() -> Option<String> {
    if let Some(zone) = std::env::var("TZ").ok().filter(|zone| !zone.is_empty() && !zone.starts_with(':') && !zone.starts_with('/')) {
        return Some(zone);
    }
    let target = std::fs::read_link("/etc/localtime").ok()?;
    target.to_str()?.split_once("zoneinfo/").map(|(_, zone)| zone.to_owned())
}

/// `todayd-pod unlock`: checks a locked pod, then hands it its key, its
/// bucket and the rest (docs/areas/private-pod.md, "The unlock").
#[allow(clippy::too_many_arguments)]
fn unlock(
    url: &str,
    address: Option<SocketAddr>,
    images: &[String],
    devices: &str,
    key_file: Option<&std::path::Path>,
    plain: bool,
    store: Place,
    seen_args: &[String],
    seen_file: Option<&std::path::Path>,
    tz: Option<String>,
) -> std::io::Result<()> {
    use todayd_core::attest::{self, connect, unlock};
    let invalid = |why: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, why);
    let hash = |text: &str| attest::from_hex(text).filter(|h| h.len() == 48).ok_or_else(|| invalid(format!("Not a hash of 96 hex digits: {text}")));
    let images = images.iter().map(|i| hash(i)).collect::<Result<Vec<_>, _>>()?;
    let devices = hash(devices)?;
    let key = match (key_file, plain) {
        (Some(path), _) => Some(todayd_pod::durable::seal::key_hex(path)?),
        (None, true) => None,
        (None, false) => return Err(invalid("Give the key (--key-file), or say --plain outright to keep the journals unencrypted".into())),
    };
    let mut seen: std::collections::BTreeMap<String, u64> = match seen_file.map(std::fs::read) {
        Some(Ok(bytes)) => serde_json::from_slice(&bytes).map_err(|e| invalid(format!("{}: {e}", seen_file.unwrap().display())))?,
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => Default::default(),
    };
    for arg in seen_args {
        let (id, rev) = arg.split_once('=').and_then(|(id, rev)| Some((id, rev.parse::<u64>().ok()?))).ok_or_else(|| invalid(format!("--seen takes <journal id>=<rev>, not {arg}")))?;
        let known = seen.entry(id.to_owned()).or_default();
        *known = (*known).max(rev);
    }
    let ask = unlock::Unlock { key, plain, password: None, create: false, generation: 0, pair: false, token: None, store, credentials: s3::credentials_from_env()?, seen, time_zone: tz.or_else(local_zone), meter: None };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async move {
        let pod = connect::Pod { url, address, images: &images, devices: &devices };
        let attested = connect::connect(&pod).await.map_err(std::io::Error::other)?;
        println!("Trusted: {} runs image {}.", attested.document.module_id, attest::hex(attested.document.pcr(0)));
        let started = std::time::Instant::now();
        let unlocked = unlock::unlock(&attested, url, &ask).await.map_err(|refused| std::io::Error::other(refused.message))?;
        let took = started.elapsed().as_millis();
        if unlocked.again {
            println!("It was unlocked already: it has the new credentials ({took} ms).");
        } else {
            println!("Unlocked in {took} ms, in the time zone {}.", ask.time_zone.as_deref().unwrap_or("it booted with"));
        }
        for journal in &unlocked.journals {
            println!("  {}\t{}\trev {}", journal.id, journal.name, journal.rev);
        }
        if let Some(memory) = unlocked.memory {
            println!("Its memory: {} MB of {} MB left.", memory.available_mb, memory.total_mb);
        }
        if let Some(code) = &unlocked.pairing_code {
            println!("No devices yet. Pairing code for the first one, good for {} minutes: {code}", pairing::VALID_FOR.as_secs() / 60);
        }
        if let Some(path) = seen_file {
            // What the pod serves now is the least to accept the next time.
            let mut seen = ask.seen.clone();
            for journal in &unlocked.journals {
                let known = seen.entry(journal.id.clone()).or_default();
                *known = (*known).max(journal.rev);
            }
            std::fs::write(path, serde_json::to_vec_pretty(&seen).map_err(std::io::Error::other)?)?;
        }
        Ok(())
    })
}

/// A password kept for one run of a command: a new pod's is the next one
/// until the pod takes it.
struct OneRun(std::sync::Mutex<todayd_core::attest::session::Secrets>);

impl todayd_core::attest::session::Keychain for OneRun {
    fn read(&self) -> todayd_core::journal::Result<todayd_core::attest::session::Secrets> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn promote(&self) -> todayd_core::journal::Result<()> {
        let mut kept = self.0.lock().unwrap();
        kept.password = kept.next.take();
        Ok(())
    }

    fn forget_next(&self) -> todayd_core::journal::Result<()> {
        self.0.lock().unwrap().next = None;
        Ok(())
    }
}

/// `todayd-pod account`: an account made, or its pod opened, as an app does.
fn account(command: AccountCommand) -> std::io::Result<()> {
    use todayd_core::{
        attest::session::{self, Config, Control, Secrets, Session},
        sync::pods,
    };
    let said = |e: todayd_core::journal::Error| std::io::Error::other(e.message);
    let invalid = |why: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, why);
    let password = |path: &std::path::Path| -> std::io::Result<String> {
        let text = std::fs::read_to_string(path)?;
        let password = text.lines().next().unwrap_or_default().to_owned();
        if password.is_empty() { Err(invalid(format!("{} has no password on its first line", path.display()))) } else { Ok(password) }
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    match command {
        AccountCommand::Make { control, domain, code, password_file, images, devices, dir } => {
            let password = password(&password_file)?;
            let control = Control::at(&control, domain.as_deref()).map_err(invalid)?;
            // Held to what they must be before a code is used up.
            let probe = session::Made { pod: "amber-otter".into(), prefix: String::new() };
            Config::hosted(control.clone(), &probe, images.clone(), devices.clone()).map_err(invalid)?;
            if pods::manifest(&dir).is_some() {
                return Err(invalid(format!("{} is a device's folder already: give another for a new account", dir.display())));
            }
            let made = runtime.block_on(session::make_account(&control.address, &code, &password)).map_err(said)?;
            let config = Config::hosted(control, &made, images, devices).map_err(invalid)?;
            std::fs::create_dir_all(&dir)?;
            config.write(&dir).map_err(said)?;
            println!("Account made. Its name, to keep with the password (there is no reset):\n\n  {}\n", made.pod);
            println!("Its pod is at {}, kept under {} in the bucket.", config.url(), made.prefix);
            println!("Open it: todayd-pod account open --first --dir {} --password-file {}", dir.display(), password_file.display());
            Ok(())
        }
        AccountCommand::Open { dir, password_file, first, device } => {
            let password = password(&password_file)?;
            let config = Config::read(&dir).ok_or_else(|| invalid(format!("{} isn't a device's folder: `account make` writes one", dir.display())))?.map_err(said)?;
            if config.control.is_none() {
                return Err(invalid(format!("The pod of {} isn't a hosted one: it has no control plane", dir.display())));
            }
            let secrets = if first { Secrets { next: Some(password), ..Secrets::default() } } else { Secrets { password: Some(password), ..Secrets::default() } };
            let session = Session::new(&dir, config.clone(), Arc::new(OneRun(std::sync::Mutex::new(secrets))), &device).map_err(said)?;
            runtime.block_on(async move {
                let started = std::time::Instant::now();
                let attested = session.attested().await.map_err(said)?;
                println!("Open in {} ms: {} runs image {}, checked and unlocked.", started.elapsed().as_millis(), attested.document.module_id, todayd_core::attest::hex(attested.document.pcr(0)));
                let token = pods::list(&dir).first().and_then(|pod| pods::token(&dir, &pod.id)).ok_or_else(|| std::io::Error::other("This device isn't paired with the pod"))?;
                let journals = session.client(&token).await.map_err(said)?.journals().await.map_err(said)?;
                if journals.is_empty() {
                    println!("No journals yet.");
                }
                for journal in journals {
                    println!("  {}\t{}", journal.id, journal.name);
                }
                Ok(())
            })
        }
    }
}

/// `todayd-pod attest`: what a private pod claims, or, with an image and
/// devices to hold it against, whether it is trusted and what the check took.
fn attest(url: &str, address: Option<SocketAddr>, images: &[String], devices: Option<&str>) -> std::io::Result<()> {
    use todayd_core::attest::{self, connect};
    let hash = |text: &str| {
        attest::from_hex(text).filter(|h| h.len() == 48).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("Not a hash of 96 hex digits: {text}")))
    };
    let images = images.iter().map(|i| hash(i)).collect::<Result<Vec<_>, _>>()?;
    let devices = devices.map(hash).transpose()?;
    let milliseconds = |d: Duration| format!("{:.1} ms", d.as_secs_f64() * 1000.0);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async move {
        let (Some(devices), false) = (devices, images.is_empty()) else {
            let document = connect::claims(url, address).await.map_err(std::io::Error::other)?;
            println!("{} claims, and nothing of it was checked:", document.module_id);
            for (index, value) in document.pcrs.iter().filter(|(_, value)| value.iter().any(|b| *b != 0)) {
                println!("  PCR{index}  {}", attest::hex(value));
            }
            if document.debug_mode() {
                println!("It runs in debug mode: its image's hashes read as zero.");
            } else {
                println!("To check it: --image {} --devices {}", attest::hex(document.pcr(0)), attest::hex(document.pcr(5)));
            }
            return Ok(());
        };
        let pod = connect::Pod { url, address, images: &images, devices: &devices };
        let attested = connect::connect(&pod).await.map_err(std::io::Error::other)?;
        println!("Trusted: {} runs image {}.", attested.document.module_id, attest::hex(attested.document.pcr(0)));
        println!("  connected and got its document in {}, checked it in {}", milliseconds(attested.fetched_in), milliseconds(attested.checked_in));
        // On the connection now open: a request of the pod itself, and the
        // document's request again, which is what the check adds.
        for path in ["/health", "/attestation?nonce=00"] {
            let started = std::time::Instant::now();
            let response = attested.http.get(format!("{}{path}", url.trim_end_matches('/'))).send().await.map_err(std::io::Error::other)?;
            let status = response.status();
            response.bytes().await.map_err(std::io::Error::other)?;
            println!("  {path} on the open connection: {status} in {}", milliseconds(started.elapsed()));
        }
        Ok(())
    })
}

fn journal(journals: &std::path::Path, data: &std::path::Path, command: JournalCommand) -> std::io::Result<()> {
    let (parent, data) = folders(journals, data)?;
    journals::migrate(&parent, &data)?;
    match command {
        JournalCommand::Add { name } => {
            let entry = journals::add(&parent, &data, None, &name)?;
            println!("Made {} ({}) in {}.", name.trim(), entry.id, parent.join(&entry.folder).display());
        }
        JournalCommand::List => {
            let list = journals::list(&data)?;
            if list.is_empty() {
                println!("No journals. Make one with: todayd-pod journal add <name>");
            }
            for entry in list {
                let name = settings::identity(&parent.join(&entry.folder)).map_or_else(|| entry.folder.clone(), |i| i.name);
                println!("{}\t{name}\t{}", entry.id, entry.folder);
            }
        }
        JournalCommand::Remove { id } => match journals::remove(&parent, &data, &id)? {
            Some(moved) => println!("Removed {id}. Its files are kept in {}.", moved.display()),
            None => return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("No journal {id}"))),
        },
    }
    Ok(())
}

/// The journal named `name` (its id, name or folder) and its folder.
fn find_journal(parent: &std::path::Path, data: &std::path::Path, name: &str) -> std::io::Result<(journals::Entry, PathBuf)> {
    journals::list(data)?
        .into_iter()
        .map(|entry| {
            let root = parent.join(&entry.folder);
            (entry, root)
        })
        .find(|(entry, root)| entry.id == name || entry.folder == name || settings::same_name(&journals::identity(root, entry).name, name))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("No journal {name}; see `todayd-pod journal list`")))
}

fn storage_command(journals: &std::path::Path, data: &std::path::Path, command: StorageCommand) -> std::io::Result<()> {
    let (parent, data) = folders(journals, data)?;
    journals::migrate(&parent, &data)?;
    match command {
        StorageCommand::Connect { journal, backend, quiet, max_wait } => {
            let (entry, _) = find_journal(&parent, &data, &journal)?;
            let backend = backend_of(&parent, &data, backend, true)?;
            let journal_data = journals::data_dir(&data, &entry.id);
            let config = storage::connect(&journal_data, backend, quiet, max_wait)?;
            let place = config.backend.describe();
            match &config.backend {
                storage::Backend::Folder { .. } => println!(
                    "{} is kept in {place} from now on. A running pod copies it there within seconds, then writes changes after {} quiet minutes.",
                    entry.folder, config.quiet
                ),
                storage::Backend::Git { url, .. } => {
                    let key = storage::git::deploy_key(&storage::dir(&journal_data))?;
                    let settings = storage::git::github_https(url)
                        .map(|https| format!("{}/settings/keys/new", https.trim_end_matches(".git")))
                        .unwrap_or_else(|| "the repo's settings".into());
                    println!("{} will be kept in {place}. Add this key to the repo as a deploy key, with \"Allow write access\" ticked:\n", entry.folder);
                    println!("  {key}\n");
                    println!("On GitHub: {settings}");
                    println!("Then run: todayd-pod storage check {}", entry.id);
                    println!("\nEvery change stays in the repo's history for good, deleted days included.");
                }
            }
        }
        StorageCommand::Check { journal } => {
            let (entry, _) = find_journal(&parent, &data, &journal)?;
            let journal_data = journals::data_dir(&data, &entry.id);
            let dir = storage::dir(&journal_data);
            let Some(config) = storage::config(&dir)? else {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} isn't kept in a storage", entry.folder)));
            };
            storage::check(&dir, &config, &entry.id)?;
            storage::retry(&journal_data)?;
            println!("The pod can read and write {}. A running pod syncs within seconds.", config.backend.describe());
        }
        StorageCommand::Status { journal } => {
            let (entry, _) = find_journal(&parent, &data, &journal)?;
            let dir = storage::dir(&journals::data_dir(&data, &entry.id));
            let Some(config) = storage::config(&dir)? else {
                println!("{} isn't kept in a storage. Connect one with: todayd-pod storage connect {} folder <path>", entry.folder, entry.id);
                return Ok(());
            };
            let state = storage::state(&dir, &config);
            println!("Kept in {}", config.backend.describe());
            println!("Changes go out after {} quiet minutes, at most {} minutes apart", config.quiet, config.max_wait);
            match (&state.reached, &config.backend) {
                (Some(time), _) => println!("Last in step: {time} ({} files)", state.files.len()),
                // Most likely: its key isn't added yet.
                (None, storage::Backend::Git { .. }) => {
                    println!("Waiting for the pod's deploy key to be added to the repo, then: todayd-pod storage check {}", entry.id);
                    if let Ok(key) = std::fs::read_to_string(dir.join("deploy_key.pub")) {
                        println!("  {}", key.trim());
                    }
                }
                (None, _) => println!("Not synced yet"),
            }
            if let (Some(since), Some(_)) = (&state.failing_since, &state.reached) {
                println!("Failing since {since}");
            }
            if let Some(last) = &state.last {
                println!("Last sync {}: {}", last.time, storage::describe(last));
                if let Some(error) = &last.error {
                    println!("  Stopped: {error}");
                }
                last.held.iter().for_each(|held| println!("  {}: {}", held.path, held.reason));
            }
        }
        StorageCommand::Restore { backend } => {
            let backend = backend_of(&parent, &data, backend, false)?;
            match storage::restore::restore(&parent, &data, backend.clone()) {
                Ok(restored) => {
                    println!(
                        "Made {} ({}) from {}: {} files, in {}.",
                        restored.name,
                        restored.entry.id,
                        restored.config.backend.describe(),
                        restored.files,
                        parent.join(&restored.entry.folder).display()
                    );
                    restored.held.iter().for_each(|held| println!("  Not copied, tried again at its first sync: {}: {}", held.path, held.reason));
                    println!("It is kept there as before. Pair your devices with this pod and connect them to the journal: what they wrote since its last save there merges in.");
                }
                Err(e) if let (true, storage::Backend::Git { url, .. }) = (storage::restore::is_unreachable(&e), &backend) => {
                    let key = storage::restore::deploy_key(&data, &backend)?;
                    let page = storage::git::key_page(url).unwrap_or_else(|| "the repo's settings".into());
                    println!("The pod can't read {} yet: {e}\n", backend.describe());
                    println!("Add this key to the repo as a deploy key, with \"Allow write access\" ticked (and remove the old pod's key there):\n");
                    println!("  {key}\n");
                    println!("On GitHub: {page}");
                    println!("Then run this again.");
                    return Err(std::io::Error::other("Not restored yet"));
                }
                Err(e) => return Err(e),
            }
        }
        StorageCommand::Disconnect { journal } => {
            let (entry, _) = find_journal(&parent, &data, &journal)?;
            if storage::disconnect(&journals::data_dir(&data, &entry.id))? {
                println!("{} isn't kept in its storage any more. The files there stay; remove the pod's deploy key from the repo too, if it had one.", entry.folder);
            } else {
                println!("{} wasn't kept in a storage.", entry.folder);
            }
        }
    }
    Ok(())
}

/// The storage `arg` names. A folder must be apart from the journals and
/// data folders; it is made if missing when `make` is set.
fn backend_of(parent: &std::path::Path, data: &std::path::Path, arg: BackendArg, make: bool) -> std::io::Result<storage::Backend> {
    Ok(match arg {
        BackendArg::Folder { path } => {
            if make {
                std::fs::create_dir_all(&path)?;
            }
            let path = std::fs::canonicalize(&path)?;
            if path.starts_with(parent) || path.starts_with(data) || parent.starts_with(&path) || data.starts_with(&path) {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "The storage folder must be apart from the journals and data folders"));
            }
            storage::Backend::Folder { path }
        }
        BackendArg::Git { url, branch } => storage::Backend::Git { url: storage::git::repo_url(&url).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?, branch },
    })
}

/// Ctrl+C, or SIGTERM from `docker stop`.
async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            term.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}

/// A plain HTTP/1.1 GET of `/health`, so the image needs no curl. A pod
/// listening on every address (`0.0.0.0`) is asked on localhost.
fn health(listen: SocketAddr) -> std::io::Result<()> {
    let mut addr = listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() { [127, 0, 0, 1].into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
    }
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(stream, "GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    if reply.starts_with("HTTP/1.1 200") {
        println!("ok");
        Ok(())
    } else {
        Err(std::io::Error::other(format!("Unexpected answer: {}", reply.lines().next().unwrap_or(""))))
    }
}
