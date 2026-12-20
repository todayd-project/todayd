//! A scripted Gmail for tests: an IMAP server on this computer, without
//! TLS, that answers the commands the pod's mail client sends
//! (`agent/mail.rs`) and keeps every command it was sent, so a test can
//! hold the client to the ones that read. A search finds the messages
//! that hold every word of the query. Beside it an SMTP server that keeps
//! each mail it was handed; an address starting `bounce` is refused.

#![allow(dead_code)]

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufStream},
    net::{TcpListener, TcpStream},
};

#[derive(Default)]
struct State {
    address: String,
    password: String,
    /// Each message: its number, its thread, its bytes.
    messages: Vec<(u32, u64, Vec<u8>)>,
    commands: Vec<String>,
    searches: Vec<String>,
    examined: Vec<String>,
    gone: bool,
    /// The SMTP server takes a mail and hangs up without answering.
    silent: bool,
    /// Each mail handed over: who from, to whom, and its bytes as text.
    sent: Vec<(String, Vec<String>, String)>,
}

#[derive(Clone)]
pub struct FakeMail {
    pub imap: SocketAddr,
    pub smtp: SocketAddr,
    state: Arc<Mutex<State>>,
}

/// The mailbox of all mail, named as a Korean account's is.
const ALL: &str = "[Gmail]/전체보관함";

impl FakeMail {
    pub async fn start(address: &str, password: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let state = Arc::new(Mutex::new(State { address: address.into(), password: password.into(), ..State::default() }));
        let post = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Self { imap: listener.local_addr().unwrap(), smtp: post.local_addr().unwrap(), state: state.clone() };
        let posting = state.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = post.accept().await {
                let state = posting.clone();
                tokio::spawn(async move {
                    let mut io = BufStream::new(socket);
                    let _ = take_mail(&mut io, state).await;
                });
            }
        });
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                if state.lock().unwrap().gone {
                    continue;
                }
                tokio::spawn(serve(socket, state.clone()));
            }
        });
        fake
    }

    pub fn add(&self, id: u32, thread: u64, bytes: &[u8]) {
        self.state.lock().unwrap().messages.push((id, thread, bytes.to_vec()));
    }

    /// Every command sent so far, as its verb and, for a fetch, its items.
    pub fn commands(&self) -> Vec<String> {
        self.state.lock().unwrap().commands.clone()
    }

    pub fn searches(&self) -> Vec<String> {
        self.state.lock().unwrap().searches.clone()
    }

    pub fn examined(&self) -> Vec<String> {
        self.state.lock().unwrap().examined.clone()
    }

    /// Every mail handed to the SMTP server: from, to, and its text.
    pub fn sent(&self) -> Vec<(String, Vec<String>, String)> {
        self.state.lock().unwrap().sent.clone()
    }

    /// From now on the SMTP server takes a mail's text and hangs up
    /// without saying whether it has it.
    pub fn lose_the_answer(&self) {
        self.state.lock().unwrap().silent = true;
    }

    /// Closes every connection from now on as soon as it opens.
    pub fn hang_up(&self) {
        self.state.lock().unwrap().gone = true;
    }
}

/// A quoted string at the start of `text`, unescaped, and what follows.
fn unquote(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = text.strip_prefix('"')?.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, &text[at + 2..])),
            '\\' => out.push(chars.next()?.1),
            c => out.push(c),
        }
    }
    None
}

async fn serve(socket: TcpStream, state: Arc<Mutex<State>>) {
    let mut io = BufStream::new(socket);
    let _ = talk(&mut io, state).await;
}

async fn talk(io: &mut BufStream<TcpStream>, state: Arc<Mutex<State>>) -> std::io::Result<()> {
    let say = |text: String| async move { text };
    io.write_all(b"* OK Gimap ready\r\n").await?;
    io.flush().await?;
    let mut signed_in = false;
    let mut open = false;
    loop {
        let mut line = String::new();
        if io.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let line = line.trim_end_matches(['\r', '\n']).to_owned();
        let Some((tag, rest)) = line.split_once(' ') else { continue };
        let reply = if let Some(args) = rest.strip_prefix("LOGIN ") {
            state.lock().unwrap().commands.push("LOGIN".into());
            let who = unquote(args).and_then(|(user, rest)| Some((user, unquote(rest.trim_start())?.0)));
            let s = state.lock().unwrap();
            signed_in = who.is_some_and(|(user, pass)| user == s.address && pass == s.password);
            if signed_in { format!("{tag} OK signed in\r\n") } else { format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n") }
        } else if rest == "LOGOUT" {
            state.lock().unwrap().commands.push("LOGOUT".into());
            io.write_all(format!("* BYE\r\n{tag} OK bye\r\n").as_bytes()).await?;
            io.flush().await?;
            return Ok(());
        } else if !signed_in {
            format!("{tag} BAD sign in first\r\n")
        } else if rest.starts_with("LIST ") {
            state.lock().unwrap().commands.push("LIST".into());
            format!("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren \\All) \"/\" {{{}}}\r\n{ALL}\r\n* LIST (\\HasNoChildren) \"/\" \"todayd\"\r\n{tag} OK listed\r\n", ALL.len())
        } else if let Some(args) = rest.strip_prefix("EXAMINE ") {
            let name = unquote(args).map(|(name, _)| name).unwrap_or_default();
            let mut s = state.lock().unwrap();
            s.commands.push("EXAMINE".into());
            s.examined.push(name.clone());
            open = name == ALL || name == "todayd";
            if open { format!("* 4 EXISTS\r\n{tag} OK [READ-ONLY] opened\r\n") } else { format!("{tag} NO [NONEXISTENT] Unknown Mailbox: {name} (Failure)\r\n") }
        } else if !open {
            format!("{tag} BAD no mailbox open\r\n")
        } else if let Some(args) = rest.strip_prefix("UID SEARCH CHARSET UTF-8 X-GM-RAW {") {
            let size: usize = args.trim_end_matches('}').parse().unwrap_or(0);
            io.write_all(b"+ go on\r\n").await?;
            io.flush().await?;
            let mut query = vec![0; size];
            io.read_exact(&mut query).await?;
            let mut end = String::new();
            io.read_line(&mut end).await?;
            let query = String::from_utf8_lossy(&query).into_owned();
            let mut s = state.lock().unwrap();
            s.commands.push("UID SEARCH".into());
            s.searches.push(query.clone());
            let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
            let ids: Vec<String> = s.messages.iter().filter(|(_, _, bytes)| words.iter().all(|w| String::from_utf8_lossy(bytes).to_lowercase().contains(w))).map(|(id, _, _)| id.to_string()).collect();
            format!("* SEARCH {}\r\n{tag} OK found\r\n", ids.join(" "))
        } else if let Some(args) = rest.strip_prefix("UID FETCH ") {
            let (set, items) = args.split_once(' ').unwrap_or((args, ""));
            state.lock().unwrap().commands.push(format!("UID FETCH {items}"));
            let most: usize = items.rsplit_once("<0.").and_then(|(_, n)| n.trim_end_matches([')', '>']).parse().ok()).unwrap_or(usize::MAX);
            let wanted: Vec<u32> = set.split(',').filter_map(|n| n.parse().ok()).collect();
            let messages = state.lock().unwrap().messages.clone();
            for (n, (id, thread, bytes)) in messages.iter().filter(|(id, _, _)| wanted.contains(id)).enumerate() {
                let part = &bytes[..bytes.len().min(most)];
                io.write_all(format!("* {} FETCH (X-GM-THRID {thread} UID {id} BODY[]<0> {{{}}}\r\n", n + 1, part.len()).as_bytes()).await?;
                io.write_all(part).await?;
                io.write_all(b")\r\n").await?;
            }
            format!("{tag} OK fetched\r\n")
        } else {
            // Anything else is kept, so a test sees it, and refused.
            state.lock().unwrap().commands.push(rest.to_owned());
            format!("{tag} BAD unknown command\r\n")
        };
        io.write_all(say(reply).await.as_bytes()).await?;
        io.flush().await?;
    }
}

async fn take_mail(io: &mut BufStream<TcpStream>, state: Arc<Mutex<State>>) -> std::io::Result<()> {
    async fn say(io: &mut BufStream<TcpStream>, text: &str) -> std::io::Result<()> {
        io.write_all(text.as_bytes()).await?;
        io.write_all(b"\r\n").await?;
        io.flush().await
    }
    say(io, "220 smtp ready").await?;
    let (mut signed_in, mut from, mut to) = (false, String::new(), Vec::new());
    loop {
        let mut line = String::new();
        if io.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let line = line.trim_end_matches(['\r', '\n']).to_owned();
        let inside = |text: &str| text.split_once('<').and_then(|(_, rest)| rest.split_once('>')).map(|(a, _)| a.to_owned()).unwrap_or_default();
        if line.starts_with("EHLO ") {
            say(io, "250-smtp at your service\r\n250 AUTH PLAIN").await?;
        } else if let Some(login) = line.strip_prefix("AUTH PLAIN ") {
            use base64::Engine;
            let given = base64::engine::general_purpose::STANDARD.decode(login).unwrap_or_default();
            let wanted = {
                let s = state.lock().unwrap();
                format!("\0{}\0{}", s.address, s.password)
            };
            signed_in = given == wanted.as_bytes();
            say(io, if signed_in { "235 2.7.0 Accepted" } else { "535-5.7.8 Username and Password not accepted.\r\n535 5.7.8 BadCredentials" }).await?;
        } else if line == "QUIT" {
            return say(io, "221 bye").await;
        } else if !signed_in {
            say(io, "530 5.7.0 Authentication Required").await?;
        } else if line.starts_with("MAIL FROM:") {
            from = inside(&line);
            say(io, "250 2.1.0 OK").await?;
        } else if line.starts_with("RCPT TO:") {
            let address = inside(&line);
            if address.starts_with("bounce") {
                say(io, "550 5.1.1 The email account that you tried to reach does not exist.").await?;
            } else {
                to.push(address);
                say(io, "250 2.1.5 OK").await?;
            }
        } else if line == "DATA" {
            say(io, "354 Go ahead").await?;
            let mut data = String::new();
            loop {
                let mut line = String::new();
                if io.read_line(&mut line).await? == 0 {
                    return Ok(());
                }
                if line == ".\r\n" {
                    break;
                }
                data.push_str(&line);
            }
            if state.lock().unwrap().silent {
                return Ok(());
            }
            state.lock().unwrap().sent.push((std::mem::take(&mut from), std::mem::take(&mut to), data));
            say(io, "250 2.0.0 OK").await?;
        } else {
            say(io, "502 5.5.1 Unrecognized command").await?;
        }
    }
}
