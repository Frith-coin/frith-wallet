//! Desktop wallet. It syncs from other nodes over Tor and serves none: no onion address,
//! no mining, no relaying for others. Payments are found in the blocks it downloads.
// Unsafe code is refused except for Windows calls: in `crisp_icon`, on the wallet's own
// window, and in `desktop::shell`, which makes shortcuts.
#![deny(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
mod desktop;
mod rings;
mod style;

use frith_core::{
    wallet::{Address, Error as PayError, Kind, Secrets, Short},
    words,
};
use frith_node::cli;
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Element, Length, Subscription, Task};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use style::*;

fn main() -> iced::Result {
    iced::application(Wallet::boot, Wallet::update, Wallet::view)
        .title(Wallet::title)
        .theme(style::theme())
        .subscription(Wallet::subscription)
        .font(include_bytes!("../fonts/FiraSans-Regular.ttf").as_slice())
        .font(include_bytes!("../fonts/FiraMono-Medium.ttf").as_slice())
        .default_font(SANS)
        .window(iced::window::Settings {
            size: iced::Size::new(1040.0, 700.0),
            // Windows gets the built-in icon at exact sizes instead (see `crisp_icon`).
            #[cfg(not(windows))]
            icon: iced::window::icon::from_rgba(
                include_bytes!("../icon/frith-128.rgba").to_vec(),
                128,
                128,
            )
            .ok(),
            // Linux desktops match the window to frith-wallet.desktop by this name.
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "frith-wallet".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Send,
    Receive,
    Activity,
    /// Opening an exchange wallet to its exchange.
    Exchange,
    Network,
}

enum Stage {
    /// No network.txt: the wallet does not know which network to join.
    NoNetwork,
    /// The data folder belongs to another network than the one packed with this program.
    OtherNetwork,
    /// The wallets on this computer, to open one or add another.
    Wallets,
    Create,
    /// Just created: the secret words are shown to be written down.
    Created,
    /// Three of the words are asked back before the wallet opens.
    Confirm,
    Unlock,
    Main,
}

type Answer = Result<Value, String>;

#[derive(Debug, Clone)]
enum Msg {
    /// The window's system handle, once it exists.
    Window(u64),
    Password(String),
    Repeat(String),
    Phrase(String),
    Passphrase(String),
    Restoring(bool),
    /// The list of wallets, from the opening screens.
    Wallets,
    Pick(usize),
    Add,
    Name(String),
    ForExchange(bool),
    /// Writes the file that opens this wallet to its exchange.
    Share,
    Shared(Result<PathBuf, String>),
    /// Closes the open wallet and shows the list.
    Switch,
    Create,
    Restore,
    Continue,
    Quiz(usize, String),
    Confirm,
    BackToWords,
    RevealPassword(String),
    ShowWords,
    Shown(Result<Vec<&'static str>, String>),
    HideWords,
    Unlock,
    /// The address of the wallet that opened.
    Unlocked(Result<String, String>),
    CheckAgain,
    SetAside,
    OpenFolder,
    AddToDesktop,
    OpenShare,
    Tick,
    Status(Answer),
    Received(Answer),
    Paid(Answer),
    /// Payments that no block has yet.
    Sending(Answer),
    /// Makes such a payment again, at a higher fee.
    Faster(String),
    Again(Answer),
    /// Reviews the payment again with this fee.
    Fee(u64),
    /// Whether the short address is published, asked now and then.
    Listed(Answer),
    Go(Page),
    To(String),
    Amount(String),
    Review,
    Previewed(Answer),
    /// Joins received amounts that are too small for the payment typed in.
    Join,
    Joined(Answer),
    Change,
    Send,
    Sent(Answer),
    NewPayment,
    Copy(&'static str),
    Publish,
    Published(Answer),
}

/// Received amounts being paid together, step by step, for a payment of `amount`.
struct Joining {
    amount: String,
    /// The chain's height when the last step was sent, if the node said.
    height: Option<u64>,
    /// The node has shown the last step on its way.
    under_way: bool,
}
/// Status questions in a row without an answer after which the wallet says so.
const SILENT: u32 = 3;

struct Wallet {
    /// The data folder: the main wallet's own, with the others under `wallets` in it.
    root: PathBuf,
    /// The folder of the wallet being made or open. Wallets share nothing, not even a chain
    /// file or a Tor identity, so no one can link them through this program.
    dir: PathBuf,
    /// Every wallet here, by name, the main one first.
    wallets: Vec<(String, PathBuf)>,
    /// The name typed for one more wallet.
    name: String,
    /// The wallet being made is an exchange wallet.
    for_exchange: bool,
    /// The file made for the exchange.
    shared: Option<PathBuf>,
    stage: Stage,
    password: String,
    repeat: String,
    /// Restoring from secret words rather than making a new wallet.
    restoring: bool,
    phrase: String,
    /// The optional BIP-39 passphrase.
    passphrase: String,
    /// A new wallet's words, kept only until they are confirmed.
    words: Vec<&'static str>,
    /// Positions asked back, and what was typed for each.
    quiz: Vec<(usize, String)>,
    /// This program was added to the menu and desktop.
    added: bool,
    reveal: String,
    shown: Option<Vec<&'static str>>,
    busy: bool,
    error: Option<String>,
    /// Why the node stopped, set by its thread.
    stopped: Arc<Mutex<Option<String>>>,
    started: Instant,
    ticks: u64,
    status: Option<Value>,
    /// Status questions in a row that the node did not answer.
    silent: u32,
    /// Payments to this wallet, newest first; its own change is left out.
    received: Vec<Value>,
    /// Payments it made, newest first.
    paid: Vec<Value>,
    /// Payments it made that no block has yet, newest first.
    sending: Vec<Value>,
    page: Page,
    to: String,
    amount: String,
    preview: Option<Value>,
    /// The payment typed in needs more received amounts than one payment can spend.
    pieces: bool,
    joining: Option<Joining>,
    sent: Option<String>,
    /// The payment just made waits here, because the network is full.
    held: bool,
    address: String,
    published: Option<bool>,
    copied: Option<&'static str>,
}

/// Base units as coins, with all eight decimals.
fn coins(v: u64) -> String {
    format!("{}.{:08}", v / 100_000_000, v % 100_000_000)
}

fn number(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}

/// Runs one command on the wallet's node; answers are JSON.
fn ask(dir: &Path, words: &[&str], done: fn(Answer) -> Msg) -> Task<Msg> {
    let dir = dir.to_path_buf();
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    Task::perform(
        async move {
            let node = frith_sdk::Node::open(&dir).map_err(|e| e.to_string())?;
            let refs: Vec<&str> = words.iter().map(String::as_str).collect();
            node.command(&refs).await.map_err(|e| e.to_string())
        },
        done,
    )
}

/// The node, in this process, on its own runtime; it stops only with the window.
fn start_node(dir: PathBuf, stopped: Arc<Mutex<Option<String>>>) {
    std::thread::spawn(move || {
        let why = match tokio::runtime::Runtime::new() {
            Ok(rt) => match rt.block_on(cli::run_node(&dir, &["--client".to_string()])) {
                Ok(()) => "the node stopped".to_string(),
                Err(e) => e.to_string(),
            },
            Err(e) => e.to_string(),
        };
        *stopped.lock().expect("stopped") = Some(why);
    });
}

/// Three different word positions to ask back, in order.
fn quiz_positions() -> [usize; 3] {
    use std::hash::BuildHasher;
    let state = std::collections::hash_map::RandomState::new();
    let mut picked: Vec<usize> = vec![];
    let mut k = 0u64;
    while picked.len() < 3 {
        let i = (state.hash_one(k) % words::COUNT as u64) as usize;
        if !picked.contains(&i) {
            picked.push(i);
        }
        k += 1;
    }
    picked.sort_unstable();
    [picked[0], picked[1], picked[2]]
}

/// An error from below as a sentence.
fn sentence(e: &str) -> String {
    let mut s = e.to_string();
    if let Some(first) = s.get(0..1) {
        s = first.to_uppercase() + &s[1..];
    }
    if !s.ends_with('.') {
        s.push('.');
    }
    s
}

/// What the node adds to an answer when a payment went out but its record was not saved.
fn warning(v: &Value) -> Option<String> {
    v["warning"].as_str().map(sentence)
}

/// The words in four numbered columns, read across, as on a sheet of paper.
fn words_grid<'a>(list: &[&'static str]) -> Element<'a, Msg> {
    let mut col = column![].spacing(8);
    for (r, four) in list.chunks(4).enumerate() {
        let mut line = row![].spacing(8);
        for (c, w) in four.iter().enumerate() {
            line = line.push(
                row![
                    text(format!("{:>2}", r * 4 + c + 1))
                        .font(MONO)
                        .size(SMALL)
                        .color(SLATE_SOFT),
                    text(*w).font(MONO).size(BODY),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center)
                .width(Length::FillPortion(1)),
            );
        }
        col = col.push(line);
    }
    container(col).padding([16, 18]).style(review).into()
}

/// The name of the wallet kept in the data folder itself.
const MAIN: &str = "Main";
const WALLETS: &str = "wallets";
const LONGEST_NAME: usize = 24;

fn has_wallet(dir: &Path) -> bool {
    dir.join(cli::WALLET).exists()
}

fn wallets_in(root: &Path) -> Vec<(String, PathBuf)> {
    let mut list: Vec<(String, PathBuf)> = std::fs::read_dir(root.join(WALLETS))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| has_wallet(&f.path()))
        .map(|f| (f.file_name().to_string_lossy().into_owned(), f.path()))
        .collect();
    list.sort_by_key(|(name, _)| name.to_lowercase());
    if has_wallet(root) {
        list.insert(0, (MAIN.into(), root.to_path_buf()));
    }
    list
}

/// Why `name` cannot name one more wallet. It becomes a folder, on Windows and Linux alike.
fn name_problem(name: &str, wallets: &[(String, PathBuf)]) -> Option<String> {
    let lower = name.to_lowercase();
    let numbered = |d: &str| {
        let n = lower.strip_prefix(d);
        n.is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric))
    };
    if name.is_empty() {
        Some("Enter a name.".into())
    } else if name.chars().count() > LONGEST_NAME {
        Some(format!(
            "Use at most {LONGEST_NAME} characters in the name."
        ))
    } else if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    {
        Some("Use letters, digits, spaces, - and _ in the name.".into())
    } else if lower == MAIN.to_lowercase() || wallets.iter().any(|w| w.0.to_lowercase() == lower) {
        Some("Another wallet has this name.".into())
    } else if ["con", "prn", "aux", "nul"].contains(&lower.as_str())
        || numbered("com")
        || numbered("lpt")
    {
        Some("Windows keeps this name for itself; choose another.".into())
    } else {
        None
    }
}

/// The data folder, and whether to begin with the list of wallets.
fn options(mut args: impl Iterator<Item = String>) -> (PathBuf, bool) {
    let (mut dir, mut list) = (None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--datadir" => dir = args.next().map(PathBuf::from),
            "--wallets" => list = true,
            _ => {}
        }
    }
    (dir.unwrap_or_else(cli::data_dir), list)
}

/// Opens the data folder in the system's file manager.
fn open_folder(dir: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(dir).spawn();
}

/// This program again, at the list of wallets. A new process is what ends the open wallet:
/// its node, its Tor circuits and every copy of its password and keys go with the old one.
fn switch(root: &Path) -> std::io::Result<std::process::Command> {
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.arg("--datadir").arg(root).arg("--wallets");
    Ok(c)
}

impl Wallet {
    fn boot() -> (Self, Task<Msg>) {
        let (dir, list) = options(std::env::args().skip(1));
        let mut w = Self::at(dir);
        if list && !w.wallets.is_empty() {
            w.stage = Stage::Wallets;
        }
        let icon = iced::window::latest()
            .and_then(iced::window::raw_id::<Msg>)
            .map(Msg::Window);
        (w, icon)
    }

    fn at(dir: PathBuf) -> Self {
        let mut w = Wallet {
            root: dir.clone(),
            dir,
            wallets: vec![],
            name: String::new(),
            for_exchange: false,
            shared: None,
            stage: Stage::NoNetwork,
            password: String::new(),
            repeat: String::new(),
            restoring: false,
            phrase: String::new(),
            passphrase: String::new(),
            words: vec![],
            quiz: vec![],
            added: false,
            reveal: String::new(),
            shown: None,
            busy: false,
            error: None,
            stopped: Arc::default(),
            started: Instant::now(),
            ticks: 0,
            status: None,
            silent: 0,
            received: vec![],
            paid: vec![],
            sending: vec![],
            page: Page::Overview,
            to: String::new(),
            amount: String::new(),
            preview: None,
            pieces: false,
            joining: None,
            sent: None,
            held: false,
            address: String::new(),
            published: None,
            copied: None,
        };
        w.find_stage(cli::packed_network());
        w
    }

    /// Where to begin: a network file is needed first, then a wallet.
    fn find_stage(&mut self, packed: Option<PathBuf>) {
        let network = self.dir.join("network.txt");
        if let Some(from) = packed {
            let read = |f: &Path| std::fs::read_to_string(f).unwrap_or_default();
            if !network.exists() {
                let _ =
                    std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::copy(from, &network));
            } else if cli::chain_lines(&read(&network)) != cli::chain_lines(&read(&from)) {
                self.stage = Stage::OtherNetwork;
                return;
            }
        }
        self.wallets = wallets_in(&self.root);
        self.stage = match (network.exists(), &self.wallets[..]) {
            (false, _) => Stage::NoNetwork,
            (true, []) => Stage::Create,
            (true, [(_, only)]) => {
                self.dir = only.clone();
                Stage::Unlock
            }
            (true, _) => Stage::Wallets,
        };
    }

    fn title(&self) -> String {
        match self.on_test() {
            true => "Frith wallet (test network)".into(),
            false => "Frith wallet".into(),
        }
    }

    /// Whether the data folder is a test network's, which may be started over.
    fn on_test(&self) -> bool {
        let network = std::fs::read_to_string(self.root.join("network.txt"));
        network.is_ok_and(|n| !cli::names_main(&n))
    }

    /// Renames an earlier test network's data folder, wallets and all, to make room.
    fn set_aside(&self) -> std::io::Result<()> {
        let name = self.root.file_name().unwrap_or_default().to_string_lossy();
        let free = (1..)
            .map(|n| self.root.with_file_name(format!("{name}-old-{n}")))
            .find(|to| !to.exists());
        std::fs::rename(&self.root, free.expect("some number is free"))
    }

    /// Nothing typed for one wallet is kept for another.
    fn forget_typing(&mut self) {
        for typed in [
            &mut self.password,
            &mut self.repeat,
            &mut self.phrase,
            &mut self.passphrase,
            &mut self.name,
        ] {
            typed.clear();
        }
        self.restoring = false;
        self.for_exchange = false;
        self.error = None;
    }

    /// Kept apart from the wallet file, which must never be uploaded in its place.
    fn share_folder(&self) -> PathBuf {
        self.dir.join("share")
    }

    fn wallet_name(&self) -> &str {
        let here = self.wallets.iter().find(|w| w.1 == self.dir);
        here.map_or(MAIN, |w| &w.0)
    }

    /// Checks what was typed for a new wallet and settles its folder.
    fn new_wallet_problem(&mut self) -> Option<String> {
        self.dir = self.root.clone();
        if !self.wallets.is_empty() {
            let name = self.name.trim();
            if let Some(e) = name_problem(name, &self.wallets) {
                return Some(e);
            }
            self.dir = self.root.join(WALLETS).join(name);
        }
        self.password_problem()
    }

    /// Another wallet's folder takes the network and bridges of the data folder.
    fn bring_network(&self) {
        for file in ["network.txt", "bridges.txt"] {
            let (from, to) = (self.root.join(file), self.dir.join(file));
            if from.exists() && !to.exists() {
                // Without network.txt the node says what is missing.
                let _ = std::fs::copy(from, to);
            }
        }
    }

    fn begin(&mut self) {
        cli::use_password(std::mem::take(&mut self.password));
        self.repeat.clear();
        self.bring_network();
        self.wallets = wallets_in(&self.root);
        // Making or restoring a wallet has just written it; an opened one gives its own.
        if self.address.is_empty() {
            let file = self.dir.join("address.txt");
            self.address = std::fs::read_to_string(file).unwrap_or_default();
        }
        self.started = Instant::now();
        self.stage = Stage::Main;
        start_node(self.dir.clone(), self.stopped.clone());
    }

    fn password_problem(&self) -> Option<String> {
        if self.password.chars().count() < 10 {
            Some("Use at least 10 characters.".into())
        } else if self.password != self.repeat {
            Some("The two passwords differ.".into())
        } else {
            None
        }
    }

    /// The first asked word, by its position from 1, that was not typed as shown.
    fn quiz_mistake(&self) -> Option<usize> {
        self.quiz.iter().find_map(|(i, typed)| {
            let typed = typed.trim().to_lowercase();
            let word = self.words.get(*i)?;
            let right = typed == *word || (typed.len() >= 4 && word.starts_with(&typed));
            (!right).then_some(i + 1)
        })
    }

    fn is_exchange(&self) -> bool {
        let s = self.status.as_ref();
        s.is_some_and(|s| s["exchange_wallet"].as_bool() == Some(true))
    }

    /// The exchange this wallet paid last.
    fn exchange(&self) -> Option<&Value> {
        let e = &self.status.as_ref()?["exchange"];
        e.is_object().then_some(e)
    }

    fn short(&self) -> Option<String> {
        let a: Address = self.address.trim().parse().ok()?;
        Some(a.short().to_string())
    }

    fn subscription(&self) -> Subscription<Msg> {
        match self.stage {
            Stage::Main => iced::time::every(Duration::from_secs(3)).map(|_| Msg::Tick),
            _ => Subscription::none(),
        }
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Password(p) => self.password = p,
            Msg::Repeat(p) => self.repeat = p,
            Msg::Phrase(p) => self.phrase = p,
            Msg::Passphrase(p) => self.passphrase = p,
            Msg::Restoring(on) => {
                self.restoring = on;
                self.error = None;
            }
            Msg::Wallets => {
                self.forget_typing();
                self.wallets = wallets_in(&self.root);
                self.stage = Stage::Wallets;
            }
            Msg::Pick(i) => {
                if let Some((_, dir)) = self.wallets.get(i) {
                    self.dir = dir.clone();
                    self.stage = Stage::Unlock;
                }
            }
            Msg::Add => self.stage = Stage::Create,
            Msg::Name(n) => self.name = n,
            Msg::ForExchange(on) => {
                self.for_exchange = on;
                self.error = None;
            }
            Msg::Share => {
                self.busy = true;
                self.error = None;
                let (dir, folder) = (self.dir.clone(), self.share_folder());
                // The end of its address tells one exchange's file from another's.
                let to = self.exchange().and_then(|e| e["address"].as_str());
                let to = to.unwrap_or_default();
                let to = to[to.len().saturating_sub(8)..].to_string();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let file = folder.join(format!("frith-{to}.link"));
                            // The file never changes, so one made before is as good.
                            if !file.exists() {
                                std::fs::create_dir_all(&folder)
                                    .and_then(|()| cli::link_wallet(&dir, &file))
                                    .map_err(|e| sentence(&e.to_string()))?;
                            }
                            Ok(file)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Msg::Shared,
                );
            }
            Msg::Shared(r) => {
                self.busy = false;
                match r {
                    Ok(file) => self.shared = Some(file),
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::OpenShare => open_folder(&self.share_folder()),
            Msg::Switch => match switch(&self.root).and_then(|mut c| c.spawn()) {
                Ok(_) => return iced::exit(),
                Err(e) => {
                    self.error = Some(format!("The list of wallets did not open: {e}."));
                    self.page = Page::Network;
                }
            },
            Msg::CheckAgain => self.find_stage(cli::packed_network()),
            Msg::SetAside => match self.set_aside() {
                Ok(()) => self.find_stage(cli::packed_network()),
                Err(e) => self.error = Some(e.to_string()),
            },
            Msg::OpenFolder => open_folder(&self.dir),
            Msg::AddToDesktop => match desktop::add() {
                Ok(()) => (self.added, self.error) = (true, None),
                Err(e) => self.error = Some(sentence(&e)),
            },
            Msg::Window(_handle) => {
                #[cfg(windows)]
                crisp_icon(_handle);
            }
            Msg::Create => {
                self.error = self.new_wallet_problem().or_else(|| {
                    cli::use_password(self.password.clone());
                    let kind = match self.for_exchange {
                        true => Kind::Exchange,
                        false => Kind::Ordinary,
                    };
                    match cli::create_wallet(&self.dir, &self.passphrase, kind) {
                        Ok(words) => {
                            self.words = words;
                            self.stage = Stage::Created;
                            None
                        }
                        Err(e) => Some(sentence(&e.to_string())),
                    }
                });
            }
            Msg::Restore => {
                self.error = self.new_wallet_problem().or_else(|| {
                    cli::use_password(self.password.clone());
                    match cli::restore_wallet(&self.dir, &self.phrase, &self.passphrase) {
                        Ok(()) => {
                            self.phrase.clear();
                            self.passphrase.clear();
                            self.begin();
                            None
                        }
                        Err(e) => Some(sentence(&e.to_string())),
                    }
                });
            }
            Msg::Continue => {
                self.quiz = quiz_positions().map(|i| (i, String::new())).to_vec();
                self.error = None;
                self.stage = Stage::Confirm;
            }
            Msg::Quiz(k, typed) => {
                if let Some(q) = self.quiz.get_mut(k) {
                    q.1 = typed;
                }
            }
            Msg::Confirm => match self.quiz_mistake() {
                Some(n) => {
                    self.error = Some(format!(
                        "Word {n} is not what the wallet showed. Check your paper, or go back to the words."
                    ));
                }
                None => {
                    self.words.clear();
                    self.quiz.clear();
                    self.passphrase.clear();
                    self.begin();
                }
            },
            Msg::BackToWords => {
                self.error = None;
                self.stage = Stage::Created;
            }
            Msg::RevealPassword(p) => self.reveal = p,
            Msg::ShowWords => {
                self.busy = true;
                let file = self.dir.join(cli::WALLET);
                let password = std::mem::take(&mut self.reveal);
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
                            let opened = Secrets::unlock(&bytes, password.as_bytes());
                            let secrets = opened.ok_or("Wrong password.")?;
                            secrets.words().ok_or_else(|| {
                                "This wallet was made before wallets had secret words; its backup is the wallet file.".to_string()
                            })
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Msg::Shown,
                );
            }
            Msg::Shown(r) => {
                self.busy = false;
                match r {
                    // Not once the person has gone to another page.
                    Ok(words) => {
                        self.shown = (self.page == Page::Network).then_some(words);
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::HideWords => self.shown = None,
            Msg::Unlock => {
                self.busy = true;
                self.error = None;
                let file = self.dir.join(cli::WALLET);
                let password = self.password.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
                            let opened = Secrets::unlock(&bytes, password.as_bytes());
                            let opened = opened.ok_or_else(|| {
                                "Wrong password, or the wallet file is damaged.".to_string()
                            })?;
                            let address = opened.address().map_err(|e| e.to_string())?;
                            Ok(address.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Msg::Unlocked,
                );
            }
            Msg::Unlocked(r) => {
                self.busy = false;
                match r {
                    Ok(address) => {
                        self.address = address;
                        self.begin();
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Tick => {
                self.ticks += 1;
                let mut tasks = vec![ask(&self.dir, &["status"], Msg::Status)];
                let lists = matches!(self.page, Page::Overview | Page::Activity);
                if self.status.is_some()
                    && (self.received.is_empty() || lists && self.ticks.is_multiple_of(5))
                {
                    tasks.push(ask(&self.dir, &["received", "0"], Msg::Received));
                    tasks.push(ask(&self.dir, &["sent", "0"], Msg::Paid));
                    tasks.push(ask(&self.dir, &["sending"], Msg::Sending));
                }
                // Once published it is asked rarely: a change of branch can undo it.
                let pause = match self.published {
                    Some(true) => 200,
                    _ => 10,
                };
                if self.status.is_some()
                    && self.ticks % pause == 1
                    && let Some(s) = self.short()
                {
                    tasks.push(ask(&self.dir, &["validate", &s], Msg::Listed));
                }
                return Task::batch(tasks);
            }
            Msg::Status(Ok(v)) => {
                let (moving, height) = (number(&v, "moving") > 0, number(&v, "height"));
                self.status = Some(v);
                self.silent = 0;
                if let Some(j) = self.joining.as_mut().filter(|_| !self.busy) {
                    j.under_way |= moving;
                    // The last step is in a block, which may have come between two looks:
                    // the next step can spend what it made.
                    let taken = j.under_way || j.height.is_some_and(|h| height > h);
                    if taken && !moving {
                        return self.join();
                    }
                }
            }
            Msg::Status(Err(_)) => self.silent = self.silent.saturating_add(1),
            Msg::Received(Ok(Value::Array(mut list))) => {
                list.retain(|r| r["kind"] != "change");
                list.sort_by_key(|r| std::cmp::Reverse(number(r, "height")));
                self.received = list;
            }
            Msg::Received(_) => {}
            Msg::Paid(Ok(Value::Array(mut list))) => {
                list.sort_by_key(|r| std::cmp::Reverse(number(r, "height")));
                self.paid = list;
            }
            Msg::Paid(_) => {}
            Msg::Sending(Ok(Value::Array(mut list))) => {
                list.reverse();
                self.sending = list;
            }
            Msg::Sending(_) => {}
            Msg::Faster(id) => {
                self.error = None;
                self.busy = true;
                return ask(&self.dir, &["faster", &id], Msg::Again);
            }
            Msg::Again(r) => {
                self.busy = false;
                match r {
                    Ok(v) => {
                        self.preview = Some(v);
                        self.sent = None;
                        self.page = Page::Send;
                    }
                    Err(e) => self.error = Some(sentence(&e)),
                }
            }
            Msg::Fee(fee) => {
                self.error = None;
                self.busy = true;
                let (to, amount) = (self.to.trim().to_string(), self.amount.trim().to_string());
                let words = ["pay", &to, &amount, "fee", &coins(fee)];
                return ask(&self.dir, &words, Msg::Previewed);
            }
            Msg::Listed(Ok(v)) => self.published = v["published"].as_bool(),
            Msg::Listed(Err(_)) => {}
            Msg::Published(Ok(v)) => {
                // A preview of publishing the address, from the Publish button.
                self.preview = Some(v);
                self.sent = None;
                self.page = Page::Send;
            }
            Msg::Published(Err(e)) => self.error = Some(e),
            Msg::Go(p) => {
                self.page = p;
                self.error = None;
                self.copied = None;
                self.shown = None;
                self.reveal.clear();
            }
            Msg::To(t) => self.to = t,
            Msg::Amount(a) => self.amount = a,
            Msg::Review => {
                let (to, amount) = (self.to.trim().to_string(), self.amount.trim().to_string());
                if to.is_empty() || amount.is_empty() {
                    self.error = Some("Enter an address and an amount.".into());
                    return Task::none();
                }
                self.error = None;
                self.pieces = false;
                self.busy = true;
                return ask(&self.dir, &["pay", &to, &amount], Msg::Previewed);
            }
            Msg::Previewed(r) => {
                self.busy = false;
                match r {
                    Ok(v) => self.preview = Some(v),
                    Err(e) => {
                        self.pieces = e == PayError::Pieces.to_string();
                        self.error = Some(sentence(&e));
                    }
                }
            }
            Msg::Join => {
                let amount = self.amount.trim().to_string();
                self.joining = Some(Joining {
                    amount,
                    height: None,
                    under_way: false,
                });
                return self.join();
            }
            Msg::Joined(r) => {
                self.busy = false;
                match r {
                    Ok(v) if v["sent"].as_array().is_none_or(Vec::is_empty) => {
                        let done = self.joining.take();
                        if done.is_some_and(|j| j.amount == self.amount.trim()) {
                            return self.update(Msg::Review);
                        }
                    }
                    Ok(v) => {
                        self.error = warning(&v);
                        if let Some(j) = &mut self.joining {
                            j.height = v["height"].as_u64();
                        }
                    }
                    Err(e) => {
                        self.joining = None;
                        self.error = Some(sentence(&e));
                    }
                }
            }
            Msg::Change => {
                // An empty form after a faster payment would invite paying a second time.
                if self
                    .preview
                    .take()
                    .is_some_and(|p| p["replaces"].is_string())
                {
                    self.page = Page::Activity;
                }
            }
            Msg::Send => {
                let Some(code) = self.preview.as_ref().and_then(|p| p["code"].as_str()) else {
                    return Task::none();
                };
                let sent = ask(&self.dir, &["confirm", code], Msg::Sent);
                self.busy = true;
                return sent;
            }
            Msg::Sent(r) => {
                self.busy = false;
                match r {
                    Ok(v) => {
                        self.sent = Some(v["sent"][0].as_str().unwrap_or("").to_string());
                        self.held = v["waits_for_room"].as_bool() == Some(true);
                        self.error = warning(&v);
                        // It may have paid another exchange than the file was made for.
                        self.shared = None;
                        self.preview = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::NewPayment => {
                self.sent = None;
                self.error = None;
                self.to.clear();
                self.amount.clear();
            }
            Msg::Copy(which) => {
                let content = match which {
                    "short" => self.short().unwrap_or_default(),
                    _ => self.address.trim().to_string(),
                };
                if !content.is_empty() {
                    self.copied = Some(which);
                    return iced::clipboard::write(content);
                }
            }
            Msg::Publish => {
                self.error = None;
                return ask(&self.dir, &["publish"], Msg::Published);
            }
        }
        Task::none()
    }

    /// The next step of joining coins for the payment typed in.
    fn join(&mut self) -> Task<Msg> {
        let Some(j) = &mut self.joining else {
            return Task::none();
        };
        (j.height, j.under_way) = (None, false);
        self.error = None;
        self.pieces = false;
        self.busy = true;
        ask(&self.dir, &["join", &j.amount], Msg::Joined)
    }

    fn view(&self) -> Element<'_, Msg> {
        match self.stage {
            Stage::NoNetwork => self.no_network(),
            Stage::OtherNetwork => self.other_network(),
            Stage::Wallets => self.list(),
            Stage::Create => self.create(),
            Stage::Created => self.created(),
            Stage::Confirm => self.confirm(),
            Stage::Unlock => self.unlock(),
            Stage::Main => self.main(),
        }
    }

    /// The opening screens: the wordmark and rings on forest, the form on paper.
    fn gate<'a>(&self, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
        let mark = column![
            text("frith").font(MONO).size(DISPLAY).color(LICHEN),
            iced::widget::canvas(rings::Rings {
                depth: 12,
                needed: 12
            })
            .width(260)
            .height(260),
        ]
        .spacing(36)
        .max_width(320);
        let left = container(mark)
            .center(Length::Fill)
            .width(Length::FillPortion(2))
            .style(style::rail);
        let right = container(container(body).max_width(440))
            .center(Length::Fill)
            .width(Length::FillPortion(3))
            .style(style::page);
        row![left, right].into()
    }

    fn error_line<'a>(&self) -> Element<'a, Msg> {
        match &self.error {
            Some(e) => text(e.clone()).size(BODY).color(BRICK).into(),
            None => Space::new().into(),
        }
    }

    fn no_network(&self) -> Element<'_, Msg> {
        self.gate(
            column![
                text("network.txt is missing").size(HEAD),
                text(self.dir.display().to_string())
                    .font(MONO)
                    .size(SMALL)
                    .color(SLATE_SOFT),
                row![
                    button(text("Check again"))
                        .padding([8, 18])
                        .style(primary)
                        .on_press(Msg::CheckAgain),
                    button(text("Open the folder"))
                        .padding([8, 18])
                        .style(secondary)
                        .on_press(Msg::OpenFolder),
                ]
                .spacing(12),
            ]
            .spacing(16),
        )
    }

    fn other_network(&self) -> Element<'_, Msg> {
        let mut choices = row![].spacing(12);
        // A main network's folder is never moved by a button.
        if self.on_test() {
            choices = choices.push(
                button(text("Set them aside and start new"))
                    .padding([8, 18])
                    .style(primary)
                    .on_press(Msg::SetAside),
            );
        }
        choices = choices.push(
            button(text("Open the folder"))
                .padding([8, 18])
                .style(secondary)
                .on_press(Msg::OpenFolder),
        );
        self.gate(
            column![
                text("These wallets belong to another Frith network").size(HEAD),
                text(self.dir.display().to_string())
                    .font(MONO)
                    .size(SMALL)
                    .color(SLATE_SOFT),
                choices,
                self.error_line(),
            ]
            .spacing(16),
        )
    }

    fn list(&self) -> Element<'_, Msg> {
        let mut names = column![].spacing(10);
        for (i, (name, _)) in self.wallets.iter().enumerate() {
            names = names.push(
                button(text(name).size(LEAD).wrapping(text::Wrapping::WordOrGlyph))
                    .width(Length::Fill)
                    .padding([14, 18])
                    .style(style::entry)
                    .on_press(Msg::Pick(i)),
            );
        }
        self.gate(
            column![
                text("Wallets").size(HEAD),
                container(scrollable(names).spacing(8)).max_height(440),
                button(text("Add a wallet"))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press(Msg::Add),
            ]
            .spacing(20),
        )
    }

    /// The way back to the list, once there is a wallet to list.
    fn to_list(&self) -> Option<Element<'_, Msg>> {
        (!self.wallets.is_empty()).then(|| {
            button(text("Wallets"))
                .padding([8, 18])
                .style(secondary)
                .on_press_maybe((!self.busy).then_some(Msg::Wallets))
                .into()
        })
    }

    fn create(&self) -> Element<'_, Msg> {
        let name = (!self.wallets.is_empty()).then(|| {
            text_input("Name", &self.name)
                .id("name")
                .on_input(Msg::Name)
                .padding(10)
                .style(input)
        });
        let password = text_input("Password, at least 10 characters", &self.password)
            .id("password")
            .secure(true)
            .on_input(Msg::Password)
            .padding(10)
            .style(input);
        let action = if self.restoring {
            Msg::Restore
        } else {
            Msg::Create
        };
        let repeat = text_input("The same password again", &self.repeat)
            .id("repeat")
            .secure(true)
            .on_input(Msg::Repeat)
            .on_submit(action)
            .padding(10)
            .style(input);
        let passphrase = text_input("Extra passphrase, optional", &self.passphrase)
            .id("passphrase")
            .secure(true)
            .on_input(Msg::Passphrase)
            .padding(10)
            .style(input);
        let kind = iced::widget::checkbox(self.for_exchange)
            .label("Exchange wallet")
            .on_toggle(Msg::ForExchange)
            .size(18)
            .text_size(BODY)
            .style(style::tick);
        let exchange = self.for_exchange.then(|| {
            text("It can never become a normal wallet.")
                .size(BODY)
                .color(OCHRE)
        });
        if self.restoring {
            let phrase = text_input("The 36 secret words, in order", &self.phrase)
                .id("phrase")
                .on_input(Msg::Phrase)
                .padding(10)
                .font(MONO)
                .style(input);
            return self.gate(
                column![
                    text("Restore a wallet").size(HEAD),
                    name,
                    phrase,
                    passphrase,
                    Space::new().height(6),
                    password,
                    repeat,
                    button(text("Restore the wallet"))
                        .padding([8, 18])
                        .style(primary)
                        .on_press(Msg::Restore),
                    self.error_line(),
                    Space::new().height(12),
                    row![
                        button(text("Make a new wallet instead"))
                            .padding([8, 18])
                            .style(secondary)
                            .on_press(Msg::Restoring(false)),
                        self.to_list(),
                    ]
                    .spacing(12),
                ]
                .spacing(12),
            );
        }
        self.gate(
            column![
                text("Make a wallet").size(HEAD),
                name,
                password,
                repeat,
                passphrase,
                kind,
                exchange,
                button(text("Make the wallet"))
                    .padding([8, 18])
                    .style(primary)
                    .on_press(Msg::Create),
                self.error_line(),
                Space::new().height(12),
                text("Already have secret words?").size(LEAD),
                row![
                    button(text("Restore from secret words"))
                        .padding([8, 18])
                        .style(secondary)
                        .on_press(Msg::Restoring(true)),
                    self.to_list(),
                ]
                .spacing(12),
            ]
            .spacing(12),
        )
    }

    fn created(&self) -> Element<'_, Msg> {
        self.gate(
            column![
                text("Write down your secret words").size(HEAD),
                words_grid(&self.words),
                text("Never share these words.").size(BODY).color(OCHRE),
                button(text("I wrote them down"))
                    .padding([8, 18])
                    .style(primary)
                    .on_press(Msg::Continue),
            ]
            .spacing(16),
        )
    }

    fn confirm(&self) -> Element<'_, Msg> {
        let mut col = column![text("Check your paper").size(HEAD),].spacing(14);
        for (k, (i, typed)) in self.quiz.iter().enumerate() {
            col = col.push(
                row![
                    text(format!("Word {}", i + 1)).size(BODY).width(90),
                    text_input("", typed)
                        .id(format!("quiz{k}"))
                        .on_input(move |t| Msg::Quiz(k, t))
                        .on_submit(Msg::Confirm)
                        .padding(10)
                        .font(MONO)
                        .style(input),
                ]
                .spacing(12)
                .align_y(iced::Alignment::Center),
            );
        }
        col = col.push(
            row![
                button(text("Open the wallet"))
                    .padding([8, 18])
                    .style(primary)
                    .on_press(Msg::Confirm),
                button(text("Show the words again"))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press(Msg::BackToWords),
            ]
            .spacing(12),
        );
        self.gate(col.push(self.error_line()))
    }

    fn unlock(&self) -> Element<'_, Msg> {
        let field = text_input("Password", &self.password)
            .id("unlock")
            .secure(true)
            .on_input(Msg::Password)
            .padding(10)
            .style(input);
        let field = if self.busy {
            field
        } else {
            field.on_submit(Msg::Unlock)
        };
        let open = button(text(if self.busy { "Unlocking" } else { "Unlock" }))
            .padding([8, 18])
            .style(primary)
            .on_press_maybe((!self.busy).then_some(Msg::Unlock));
        let title = match self.wallets.len() {
            0 | 1 => "Unlock the wallet".to_string(),
            _ => format!("Unlock {}", self.wallet_name()),
        };
        self.gate(
            column![
                text(title).size(HEAD).wrapping(text::Wrapping::WordOrGlyph),
                field,
                row![open, self.to_list()].spacing(12),
                self.error_line(),
            ]
            .spacing(14),
        )
    }

    fn main(&self) -> Element<'_, Msg> {
        let place = |label: &'static str, page: Page| {
            let current = self.page == page;
            row![
                container(Space::new().width(4).height(24)).style(style::bar(current)),
                button(text(label).size(LEAD))
                    .padding([6, 14])
                    .style(style::place(current))
                    .on_press(Msg::Go(page)),
            ]
            .align_y(iced::Alignment::Center)
        };
        let rail = container(
            column![
                text("frith").font(MONO).size(HEAD).color(LICHEN),
                text(self.wallet_name())
                    .size(BODY)
                    .color(FOREST_TEXT)
                    .wrapping(text::Wrapping::WordOrGlyph),
                self.is_exchange()
                    .then(|| text("Exchange wallet").size(SMALL).color(LICHEN)),
                Space::new().height(22),
                place("Overview", Page::Overview),
                place("Send", Page::Send),
                place("Receive", Page::Receive),
                place("Activity", Page::Activity),
                self.is_exchange()
                    .then(|| place("Exchange", Page::Exchange)),
                place("Network", Page::Network),
                Space::new().height(Length::Fill),
                button(text("Wallets").size(BODY))
                    .padding([6, 14])
                    .style(style::ghost)
                    .on_press_maybe((!self.busy).then_some(Msg::Switch)),
                Space::new().height(8),
                text(self.sync_line()).size(SMALL).color(FOREST_TEXT),
            ]
            .spacing(6)
            .padding([32, 22]),
        )
        .width(220)
        .height(Length::Fill)
        .style(style::rail);
        let page = match self.page {
            Page::Overview => self.overview(),
            Page::Send => pad(self.send()),
            Page::Receive => pad(self.receive()),
            Page::Activity => pad(self.activity()),
            Page::Exchange => pad(self.share()),
            Page::Network => pad(self.network()),
        };
        let body = container(scrollable(page).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::page);
        row![rail, body].into()
    }

    fn sync_line(&self) -> String {
        if let Some(why) = self.stopped.lock().expect("stopped").as_ref() {
            return format!("Stopped: {why}");
        }
        let peers = |s: &Value| match number(s, "peers") {
            1 => "1 peer".to_string(),
            n => format!("{n} peers"),
        };
        match &self.status {
            None => format!("Connecting to Tor, {} s", self.started.elapsed().as_secs()),
            Some(s) if self.silent >= SILENT => {
                format!("The node does not answer\nBlock {}", number(s, "height"))
            }
            Some(s) if s["synced"].as_bool() == Some(true) => {
                format!("Up to date at block {}\n{}", number(s, "height"), peers(s))
            }
            Some(s) if number(s, "peers") == 0 => format!(
                "Connecting to {}, {} s\nBlock {}",
                match s["online"].as_bool() {
                    Some(false) => "Tor",
                    _ => "other nodes",
                },
                self.started.elapsed().as_secs(),
                number(s, "height")
            ),
            Some(s) => format!("Catching up, block {}\n{}", number(s, "height"), peers(s)),
        }
    }

    fn waiting(&self) -> Element<'_, Msg> {
        let why = self.stopped.lock().expect("stopped").clone();
        match why {
            Some(e) => column![
                text("The wallet's node stopped").size(HEAD),
                text(e).size(BODY).color(BRICK),
            ]
            .spacing(14)
            .into(),
            None => column![text("Connecting").size(HEAD),].spacing(14).into(),
        }
    }

    fn overview(&self) -> Element<'_, Msg> {
        let Some(s) = &self.status else {
            return pad(self.waiting());
        };
        let spendable = coins(number(s, "spendable"));
        let (whole, part) = spendable.split_once('.').unwrap_or((&spendable, ""));
        let balance = row![
            text(whole.to_string())
                .font(MONO)
                .size(DISPLAY)
                .color(PAPER),
            text(format!(".{part}")).font(MONO).size(HEAD).color(LICHEN),
            text(" frith").size(HEAD).color(FOREST_TEXT),
        ]
        .align_y(iced::Alignment::End);
        let maturing = number(s, "maturing");
        let mut left = column![text("Spendable").size(LEAD).color(FOREST_TEXT), balance,]
            .spacing(8)
            .width(Length::Fill);
        for (amount, state) in [(maturing, "maturing"), (number(s, "moving"), "sending")] {
            if amount > 0 {
                let line = format!("{} {state}", coins(amount));
                left = left.push(text(line).size(BODY).color(FOREST_TEXT));
            }
        }
        left = left.push(Space::new().height(10)).push(
            row![
                button(text("Send").size(LEAD))
                    .padding([10, 26])
                    .style(style::bright)
                    .on_press(Msg::Go(Page::Send)),
                button(text("Receive").size(LEAD))
                    .padding([10, 26])
                    .style(style::ghost)
                    .on_press(Msg::Go(Page::Receive)),
            ]
            .spacing(12),
        );
        // The rings follow the newest payment that is not final yet.
        let open = self
            .received
            .iter()
            .find(|r| r["final"].as_bool() != Some(true));
        let (depth, needed, caption) = match open {
            Some(r) => (
                number(r, "depth"),
                number(r, "advised_depth").max(1),
                Some(format!(
                    "{} of {} blocks",
                    number(r, "depth"),
                    number(r, "advised_depth")
                )),
            ),
            None => (10, 10, None),
        };
        let growth = column![
            iced::widget::canvas(rings::Rings { depth, needed })
                .width(170)
                .height(170),
            caption.map(|c| text(c).size(SMALL).color(FOREST_TEXT)),
        ]
        .spacing(10)
        .align_x(iced::Alignment::Center);
        let band = container(
            row![left, growth]
                .spacing(32)
                .align_y(iced::Alignment::Center),
        )
        .padding([36, 48])
        .width(Length::Fill)
        .style(style::canopy);
        let col = column![
            self.warnings(s),
            text("Recent payments").size(TITLE),
            self.payments(6),
        ]
        .spacing(12);
        column![band, pad(col)].into()
    }

    fn warnings<'a>(&self, s: &Value) -> Element<'a, Msg> {
        let list: Vec<String> = s["warnings"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|w| w.as_str())
                    .map(|w| w.trim_start_matches("WARNING ").to_string())
                    .collect()
            })
            .unwrap_or_default();
        if list.is_empty() {
            return Space::new().into();
        }
        let mut col = column![].spacing(8);
        for w in list {
            let mut w = w;
            if let Some(first) = w.get(0..1) {
                w = first.to_uppercase() + &w[1..];
            }
            if !w.ends_with('.') {
                w.push('.');
            }
            col = col.push(text(w).size(BODY));
        }
        container(col).padding(16).style(caution).into()
    }

    fn payment_row<'a>(&self, r: &Value) -> Element<'a, Msg> {
        let what = match r["kind"].as_str() {
            Some("reward") => "Mining reward".to_string(),
            Some("allocation") => "Allocation".to_string(),
            _ => match r["sender"].as_str() {
                Some(from) => format!("Payment from {}", &from[..from.len().min(16)]),
                None => "Payment".to_string(),
            },
        };
        let (grown, needed) = rings::steps(number(r, "depth"), number(r, "advised_depth"));
        let settled = r["final"].as_bool() == Some(true);
        let depth = if settled { needed } else { grown };
        let (state, color) = if r["held_by_competing_branch"].as_bool() == Some(true) {
            ("Held by a competing branch".to_string(), OCHRE)
        } else if settled {
            ("Final".to_string(), MOSS)
        } else {
            (
                format!("{} of {}", number(r, "depth"), number(r, "advised_depth")),
                OCHRE,
            )
        };
        let mut meter = row![].spacing(3);
        for i in 0..needed {
            meter = meter
                .push(container(Space::new().width(9).height(14)).style(style::segment(i < depth)));
        }
        row![
            text(format!("+{}", coins(number(r, "amount"))))
                .font(MONO)
                .size(LEAD)
                .width(170),
            column![
                text(what).size(BODY),
                text(format!("block {}", number(r, "height")))
                    .size(SMALL)
                    .color(SLATE_SOFT),
            ]
            .width(Length::Fill),
            meter,
            text(state).size(BODY).color(color).width(150),
        ]
        .spacing(16)
        .align_y(iced::Alignment::Center)
        .into()
    }

    fn activity(&self) -> Element<'_, Msg> {
        if self.status.is_none() {
            return self.waiting();
        }
        column![
            text("Activity").size(HEAD),
            Space::new().height(8),
            self.error_line(),
            self.payments(300),
        ]
        .spacing(10)
        .into()
    }

    /// The newest `most` payments in and out.
    fn payments(&self, most: usize) -> Element<'_, Msg> {
        let mut col = column![].spacing(10);
        for s in self.sending.iter().take(most) {
            col = col.push(self.sending_row(s));
        }
        let most = most.saturating_sub(self.sending.len());
        if self.received.is_empty() && self.paid.is_empty() && self.sending.is_empty() {
            col = col.push(text("No payments yet").size(BODY).color(SLATE_SOFT));
        }
        let (mut out, mut into) = (self.paid.iter().peekable(), self.received.iter().peekable());
        for _ in 0..most {
            let newest = |r: Option<&&Value>| r.map(|r| number(r, "height"));
            let row = match newest(out.peek()) > newest(into.peek()) {
                true => out.next().map(|r| self.sent_row(r)),
                false => into.next().map(|r| self.payment_row(r)),
            };
            let Some(row) = row else { break };
            col = col.push(row);
        }
        col.into()
    }

    /// A payment that no block has yet, with the way to help it along when others are ahead.
    fn sending_row<'a>(&self, r: &Value) -> Element<'a, Msg> {
        let ahead = number(r, "blocks_before");
        let (what, state, help) = match r["state"].as_str() {
            Some("waiting") if ahead == 0 => ("Sending", "waiting for a block", None),
            Some("waiting") => ("Sending", "the network is busy", Some("Speed up")),
            Some("held") => ("Waiting to send", "the network is full", Some("Speed up")),
            _ => (
                "Not sent",
                "coins are back in this wallet",
                Some("Send again"),
            ),
        };
        let what = match r["publishes"].as_bool() {
            Some(true) => format!("{what}: address"),
            _ => what.to_string(),
        };
        let help = help.filter(|_| r["amount"].is_u64());
        let id = r["tx"].as_str().unwrap_or_default().to_string();
        let end: Element<'a, Msg> = match help {
            Some(label) => button(text(label).size(BODY))
                .padding([4, 12])
                .style(secondary)
                .on_press_maybe((!self.busy).then_some(Msg::Faster(id)))
                .into(),
            None => text(format!("fee {}", coins(number(r, "fee"))))
                .size(BODY)
                .color(SLATE_SOFT)
                .into(),
        };
        let amount = match number(r, "amount") {
            0 => "0".to_string(),
            v => format!("-{}", coins(v)),
        };
        row![
            text(amount).font(MONO).size(LEAD).width(170),
            column![text(what).size(BODY), text(state).size(SMALL).color(OCHRE),]
                .width(Length::Fill),
            container(end).width(150),
        ]
        .spacing(16)
        .align_y(iced::Alignment::Center)
        .into()
    }

    fn sent_row<'a>(&self, r: &Value) -> Element<'a, Msg> {
        let (amount, what) = match number(r, "amount") {
            // A published address, or a payment to one of the wallet's own.
            0 => ("0".to_string(), "To this wallet"),
            v => (format!("-{}", coins(v)), "Sent"),
        };
        row![
            text(amount).font(MONO).size(LEAD).width(170),
            column![
                text(what).size(BODY),
                text(format!("block {}", number(r, "height")))
                    .size(SMALL)
                    .color(SLATE_SOFT),
            ]
            .width(Length::Fill),
            text(format!("fee {}", coins(number(r, "fee"))))
                .size(BODY)
                .color(SLATE_SOFT)
                .width(150),
        ]
        .spacing(16)
        .align_y(iced::Alignment::Center)
        .into()
    }

    fn send(&self) -> Element<'_, Msg> {
        if self.status.is_none() {
            return self.waiting();
        }
        if let Some(id) = &self.sent {
            let head = match self.held {
                true => "Waiting to send",
                false => "Payment sent",
            };
            let full = "The network is full. The payment goes out when there is room, as long as \
                        this wallet is open.";
            return column![
                text(head).size(HEAD),
                self.held.then(|| text(full).size(BODY)),
                text(format!("Transaction {id}"))
                    .font(MONO)
                    .size(SMALL)
                    .color(SLATE_SOFT),
                self.error_line(),
                button(text("New payment"))
                    .padding([8, 18])
                    .style(primary)
                    .on_press(Msg::NewPayment),
            ]
            .spacing(14)
            .into();
        }
        if let Some(p) = &self.preview {
            return self.review(p);
        }
        let spendable = self.status.as_ref().map_or(0, |s| number(s, "spendable"));
        let to = text_input("Full or short address", &self.to)
            .id("to")
            .on_input(Msg::To)
            .font(MONO)
            .padding(10)
            .style(input);
        let pieces: Element<'_, Msg> = match (&self.joining, self.pieces) {
            (Some(_), _) => text("The payment comes up for review once blocks have joined them.")
                .size(BODY)
                .color(SLATE_SOFT)
                .into(),
            (_, true) => row![
                button(text("Join coins").size(BODY))
                    .padding([4, 12])
                    .style(secondary)
                    .on_press_maybe((!self.busy).then_some(Msg::Join)),
                text("Each step costs the network fee.")
                    .size(BODY)
                    .color(SLATE_SOFT),
            ]
            .spacing(14)
            .align_y(iced::Alignment::Center)
            .into(),
            _ => Space::new().into(),
        };
        let amount = text_input("0.00000000", &self.amount)
            .id("amount")
            .on_input(Msg::Amount)
            .on_submit(Msg::Review)
            .font(MONO)
            .padding(10)
            .width(220)
            .style(input);
        column![
            text("Send").size(HEAD),
            Space::new().height(4),
            text("To").size(BODY),
            to,
            text("Amount").size(BODY),
            row![
                amount,
                text(format!("{} spendable", coins(spendable)))
                    .size(BODY)
                    .color(SLATE_SOFT)
            ]
            .spacing(14)
            .align_y(iced::Alignment::Center),
            Space::new().height(6),
            button(text(match (&self.joining, self.busy) {
                (Some(_), _) => "Joining coins",
                (_, true) => "Checking",
                _ => "Review payment",
            }))
            .padding([8, 18])
            .style(primary)
            .on_press_maybe((!self.busy && self.joining.is_none()).then_some(Msg::Review)),
            self.error_line(),
            pieces,
        ]
        .spacing(10)
        .into()
    }

    fn review<'a>(&self, p: &'a Value) -> Element<'a, Msg> {
        let line = |label: &'a str, value: String| {
            row![
                text(label).size(BODY).color(SLATE_SOFT).width(90),
                text(value).font(MONO).size(BODY),
            ]
        };
        let mut col = column![text("Check the payment").size(HEAD),].spacing(14);
        let to = p["to"].as_array().cloned().unwrap_or_default();
        let mut panel = column![].spacing(12);
        if to.is_empty() {
            panel = panel.push(text("Publish address").size(LEAD));
        }
        // In the form it was typed, since that is the one the recipient reads out.
        let typed = self.to.trim().parse::<Short>().is_ok();
        let form = if typed { "short" } else { "address" };
        let mut warnings = vec![];
        for t in &to {
            let times = number(t, "paid_before");
            let seen = match times {
                0 => "First payment to this address".to_string(),
                1 => "Paid once before".to_string(),
                n => format!("Paid {n} times before"),
            };
            if let Some(old) = t["looks_like"].as_str() {
                warnings.push(format!(
                    "This is not {old}, which you paid before. It only looks like it, a common \
                     theft. Check the whole address with the recipient."
                ));
            }
            panel = panel.push(
                column![
                    text("To").size(BODY).color(SLATE_SOFT),
                    address_view(t[form].as_str().unwrap_or_default()),
                    text(seen).size(BODY).color(SLATE_SOFT),
                ]
                .spacing(6),
            );
            panel = panel.push(line("Amount", coins(number(t, "amount"))));
        }
        panel = panel.push(line("Fee", coins(number(p, "fee"))));
        panel = panel.push(line("Total", coins(number(p, "total"))));
        col = col.push(container(panel).padding(20).style(style::review));
        for w in warnings {
            col = col.push(container(text(w).size(BODY)).padding(14).style(caution));
        }
        let (ahead, fee, next) = (
            number(p, "blocks_before"),
            number(p, "fee"),
            number(p, "next_fee"),
        );
        let full = p["waits_for_room"].as_bool() == Some(true);
        if ahead > 0 || full {
            let queue = match full {
                true => "The network is full. This payment waits until there is room.",
                false => "The network is busy. This payment may take longer than usual.",
            };
            let mut busy = column![text(queue).size(BODY)].spacing(10);
            // A faster payment already leads the queue at its own fee.
            if next > fee && p["replaces"].is_null() && !to.is_empty() {
                busy = busy.push(
                    button(text(format!("Use a higher fee: {}", coins(next))).size(BODY))
                        .padding([4, 12])
                        .style(secondary)
                        .on_press_maybe((!self.busy).then_some(Msg::Fee(next))),
                );
            }
            col = col.push(container(busy).padding(14).style(caution));
        }
        if p["replaces"].is_string() {
            let once = "This replaces the waiting payment. You pay only once.";
            col = col.push(text(once).size(BODY));
        }
        if p["tells_exchange_sender"].as_bool() == Some(true) {
            col = col.push(
                container(text("The exchange will see this came from you.").size(BODY))
                    .padding(14)
                    .style(caution),
            );
        }
        col.push(
            row![
                button(text(if self.busy { "Sending" } else { "Send payment" }))
                    .padding([8, 18])
                    .style(primary)
                    .on_press_maybe((!self.busy).then_some(Msg::Send)),
                button(text(match p["replaces"].is_string() {
                    true => "Cancel",
                    false => "Change payment",
                }))
                .padding([8, 18])
                .style(secondary)
                .on_press(Msg::Change),
            ]
            .spacing(12),
        )
        .push(self.error_line())
        .into()
    }

    fn receive(&self) -> Element<'_, Msg> {
        let copy = |which: &'static str, label: &'static str| {
            let label = if self.copied == Some(which) {
                "Copied"
            } else {
                label
            };
            button(text(label))
                .padding([8, 18])
                .style(secondary)
                .on_press(Msg::Copy(which))
        };
        let short = self.short().unwrap_or_default();
        let mut col = column![
            text("Receive").size(HEAD),
            Space::new().height(8),
            text("Short address").size(LEAD),
            address_view(&short),
        ]
        .spacing(12);
        col = match self.published {
            Some(true) => col.push(copy("short", "Copy short address")),
            _ => col.push(
                button(text("Publish address"))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press_maybe(self.status.as_ref().map(|_| Msg::Publish)),
            ),
        };
        col = col
            .push(Space::new().height(16))
            .push(text("Full address").size(LEAD))
            .push(address_view(self.address.trim()))
            .push(copy("full", "Copy full address"));
        col.push(self.error_line()).into()
    }

    fn share(&self) -> Element<'_, Msg> {
        let head = text("Share with exchange").size(HEAD);
        let Some(e) = self.exchange() else {
            return column![
                head,
                text("Make a deposit to an exchange first.").size(BODY),
            ]
            .spacing(14)
            .into();
        };
        let line = |label: &'static str, value: Element<'static, Msg>| {
            row![text(label).size(BODY).color(SLATE_SOFT).width(90), value]
                .align_y(iced::Alignment::Center)
        };
        let address = e["address"].as_str().unwrap_or_default();
        let customer = text(number(e, "customer").to_string())
            .font(MONO)
            .size(LEAD);
        let panel = column![
            text("Exchange").size(BODY).color(SLATE_SOFT),
            address_view(address),
            line("Customer", customer.into()),
        ]
        .spacing(10);
        let col = column![head, container(panel).padding(20).style(style::review)].spacing(14);
        if let Some(file) = &self.shared {
            return col
                .push(text("Upload this file to the exchange").size(LEAD))
                .push(
                    text(file.display().to_string())
                        .font(MONO)
                        .size(SMALL)
                        .wrapping(text::Wrapping::WordOrGlyph),
                )
                .push(
                    button(text("Open the folder"))
                        .padding([8, 18])
                        .style(primary)
                        .on_press(Msg::OpenShare),
                )
                .into();
        }
        let sees = "Only this exchange will see every payment in this wallet and its balance, \
                    past and future. Share it only if the exchange asks: this cannot be undone.";
        col.push(container(text(sees).size(BODY)).padding(14).style(caution))
            .push(
                button(text(if self.busy {
                    "Making the file"
                } else {
                    "Make the file"
                }))
                .padding([8, 18])
                .style(primary)
                .on_press_maybe((!self.busy).then_some(Msg::Share)),
            )
            .push(self.error_line())
            .into()
    }

    fn network(&self) -> Element<'_, Msg> {
        // While shown, the words have the page to themselves, in view without scrolling.
        if let Some(list) = &self.shown {
            return column![
                text("Your secret words").size(HEAD),
                words_grid(list),
                text("Never share these words.").size(BODY).color(OCHRE),
                button(text("Hide the words"))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press(Msg::HideWords),
            ]
            .spacing(14)
            .into();
        }
        let Some(s) = &self.status else {
            return self.waiting();
        };
        let line = |label: &'static str, value: String| {
            row![
                text(label).size(BODY).color(SLATE_SOFT).width(150),
                text(value).size(BODY)
            ]
        };
        let age = s["tip_time"].as_u64().map_or("unknown".to_string(), |t| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            match now.saturating_sub(t) / 60 {
                0 => "under a minute ago".into(),
                1 => "a minute ago".into(),
                m if m < 120 => format!("{m} minutes ago"),
                m => format!("{} hours ago", m / 60),
            }
        });
        column![
            text("Network").size(HEAD),
            Space::new().height(4),
            line("Network", s["network"].as_str().unwrap_or("").to_string()),
            line(
                "Blocks",
                format!(
                    "{}, {}",
                    number(s, "height"),
                    if self.silent >= SILENT {
                        "the node does not answer"
                    } else if s["synced"].as_bool() == Some(true) {
                        "up to date"
                    } else {
                        "catching up"
                    }
                )
            ),
            line("Last block", age),
            line("Peers", number(s, "peers").to_string()),
            self.warnings(s),
            Space::new().height(12),
            line("Data folder", self.dir.display().to_string()),
            row![
                button(text("Open the folder"))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press(Msg::OpenFolder),
                button(text(if self.added { "Added" } else { desktop::LABEL }))
                    .padding([8, 18])
                    .style(secondary)
                    .on_press_maybe((!self.added).then_some(Msg::AddToDesktop)),
            ]
            .spacing(12),
            Space::new().height(16),
            text("Secret words").size(TITLE),
            self.secret_words(),
        ]
        .spacing(10)
        .into()
    }

    fn secret_words(&self) -> Element<'_, Msg> {
        let field = text_input("Password", &self.reveal)
            .id("reveal")
            .secure(true)
            .on_input(Msg::RevealPassword)
            .on_submit(Msg::ShowWords)
            .padding(10)
            .width(280)
            .style(input);
        column![
            row![
                field,
                button(text(if self.busy {
                    "Opening"
                } else {
                    "Show the words"
                }))
                .padding([8, 18])
                .style(secondary)
                .on_press_maybe((!self.busy).then_some(Msg::ShowWords)),
            ]
            .spacing(12)
            .align_y(iced::Alignment::Center),
            self.error_line(),
        ]
        .spacing(10)
        .into()
    }
}

/// An address in groups of four after its prefix, which every address shares. The first
/// and last groups are marked: they are what payer and payee read to each other. A long
/// address shows only its ends.
fn address_view<'a>(address: &str) -> Element<'a, Msg> {
    let (prefix, rest) = match address.find('1') {
        Some(i) if i < 8 => address.split_at(i + 1),
        _ => ("", address),
    };
    let groups = groups(rest);
    let n = groups.len();
    let group = |g: &String, marked: bool| -> Element<'a, Msg> {
        let t = text(g.clone()).font(MONO).size(LEAD);
        match marked {
            true => container(t).padding([1, 4]).style(mark).into(),
            false => container(t).padding([1, 4]).into(),
        }
    };
    let mut r = row![
        text(prefix.to_string())
            .font(MONO)
            .size(LEAD)
            .color(SLATE_SOFT)
    ]
    .spacing(6);
    if n <= 16 {
        for (i, g) in groups.iter().enumerate() {
            r = r.push(group(g, i == 0 || i + 1 == n));
        }
    } else {
        for (i, g) in groups.iter().take(4).enumerate() {
            r = r.push(group(g, i == 0));
        }
        let hidden: usize = groups[4..n - 4].iter().map(|g| g.chars().count()).sum();
        r = r.push(text(format!("{hidden} more")).size(SMALL).color(SLATE_SOFT));
        for (i, g) in groups.iter().skip(n - 4).enumerate() {
            r = r.push(group(g, i == 3));
        }
    }
    r.align_y(iced::Alignment::Center).wrap().into()
}

/// A page's margins; its lines stay short enough to read.
fn pad<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content).padding([40, 48]).max_width(880).into()
}

/// Groups of four, with the first and last four characters always whole groups; the
/// group before the last may be shorter.
fn groups(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    if chars.len() <= 8 {
        return chars.chunks(4).map(|c| c.iter().collect()).collect();
    }
    let (head, rest) = chars.split_at(4);
    let (middle, tail) = rest.split_at(rest.len() - 4);
    let mut out = vec![head.iter().collect::<String>()];
    out.extend(middle.chunks(4).map(|c| c.iter().collect::<String>()));
    out.push(tail.iter().collect());
    out
}

/// Gives the window the program's built-in icon at the exact sizes Windows draws for this
/// screen's scaling. Iced sets only the small icon, from one picture, which the taskbar
/// then stretches.
/// shortcut: sizes are fixed at start; a move to a screen with other scaling keeps them.
#[cfg(windows)]
#[allow(unsafe_code)]
fn crisp_icon(handle: u64) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON,
        SendMessageW, WM_SETICON,
    };
    let hwnd = handle as usize as *mut core::ffi::c_void;
    // SAFETY: the handle is this process's own live window, from Iced; resource 1 is the
    // icon build.rs links into this program; a failed load returns null and is skipped.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let side = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(module, 1 as _, IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::{selector, simulator::Simulator};
    use serde_json::json;

    fn settings() -> iced::Settings {
        iced::Settings {
            fonts: vec![
                include_bytes!("../fonts/FiraSans-Regular.ttf")
                    .as_slice()
                    .into(),
                include_bytes!("../fonts/FiraMono-Medium.ttf")
                    .as_slice()
                    .into(),
            ],
            default_font: SANS,
            ..iced::Settings::default()
        }
    }

    /// The wallet password is one per process, so tests that set it take turns.
    static ONE_PASSWORD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn one_password() -> std::sync::MutexGuard<'static, ()> {
        ONE_PASSWORD.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn folder(name: &str, network: bool) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frith-wallet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        if network {
            std::fs::write(dir.join("network.txt"), "network=test\n").unwrap();
        }
        dir
    }

    /// Draws the wallet; with FRITH_WALLET_SNAPSHOTS set, writes a PNG there to look at.
    fn draw(w: &Wallet, name: &str) {
        let mut ui = Simulator::with_size(settings(), (1040.0, 700.0), w.view());
        let shot = ui.snapshot(&style::theme()).unwrap();
        if let Some(dir) = std::env::var_os("FRITH_WALLET_SNAPSHOTS") {
            let dir = PathBuf::from(dir);
            // The file name gains the renderer's name; an old one would be compared, not replaced.
            for f in std::fs::read_dir(&dir).unwrap().flatten() {
                if f.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{name}-"))
                {
                    std::fs::remove_file(f.path()).unwrap();
                }
            }
            shot.matches_image(dir.join(name)).unwrap();
        }
    }

    fn opened() -> Wallet {
        let mut w = Wallet::at(folder("main", true));
        w.stage = Stage::Main;
        w.address = Secrets::generate().address().unwrap().to_string();
        w.status = Some(json!({
            "synced": true, "height": 134, "peers": 3, "spendable": 15_042_011_856u64,
            "maturing": 94_012_574_100u64, "warnings": [], "network": "frith-testnet-10",
            "tip_time": 0, "light": true,
        }));
        w.received = vec![
            json!({"amount": 200_000_000, "height": 134, "depth": 1, "advised_depth": 10, "final": false, "held_by_competing_branch": false, "kind": "deposit", "sender": null}),
            json!({"amount": 940_125_741, "height": 120, "depth": 15, "advised_depth": 10, "final": true, "held_by_competing_branch": false, "kind": "reward", "sender": null}),
        ];
        w.paid = vec![json!({"amount": 50_000_000, "height": 131, "fee": 1_000_000, "tx": "ab"})];
        w
    }

    /// A payment that needs many small amounts: they are joined block by block, and then the
    /// payment comes up for review by itself.
    #[test]
    fn small_amounts_are_joined_and_then_the_payment_is_shown() {
        let mut w = opened();
        w.page = Page::Send;
        let address = w.address.clone();
        fill(&mut w, "to", &address);
        fill(&mut w, "amount", "50");
        press(&mut w, "Review payment");
        let _ = w.update(Msg::Previewed(Err("not enough coins".into())));
        assert!(!w.pieces, "joining is no help when the coins are not there");
        let _ = w.update(Msg::Previewed(Err(PayError::Pieces.to_string())));
        assert!(w.pieces && !w.busy);
        draw(&w, "pieces");
        assert!(!press(&mut w, "Join coins").is_empty() && w.busy);
        let step = |w: &mut Wallet, moving: u64| {
            let mut s = opened().status.unwrap();
            s["moving"] = moving.into();
            let _ = w.update(Msg::Status(Ok(s)));
        };
        step(&mut w, 0);
        let _ = w.update(Msg::Joined(Ok(json!({"sent": ["aa", "bb"], "left": 0}))));
        step(&mut w, 0);
        assert!(
            !w.busy,
            "a status from before the step does not start another"
        );
        draw(&w, "joining");
        step(&mut w, 40);
        assert!(!w.busy && w.joining.is_some());
        step(&mut w, 0);
        assert!(w.busy, "the next step");
        let next = json!({"sent": ["cc"], "left": 0, "height": 134, "warning": "disk full"});
        let _ = w.update(Msg::Joined(Ok(next)));
        assert_eq!(w.error.as_deref(), Some("Disk full."));
        step(&mut w, 0);
        assert!(!w.busy, "no block since that step");
        let mut later = opened().status.unwrap();
        later["height"] = 135.into();
        let _ = w.update(Msg::Status(Ok(later)));
        assert!(w.busy, "a block took it between two looks");
        let _ = w.update(Msg::Joined(Ok(json!({"sent": [], "left": 0}))));
        assert!(
            w.joining.is_none() && w.busy,
            "the payment is reviewed again"
        );
        // Another amount typed meanwhile is left alone, and a failed step ends it.
        w.busy = false;
        let _ = w.update(Msg::Join);
        w.amount = "7".into();
        let _ = w.update(Msg::Joined(Ok(json!({"sent": [], "left": 0}))));
        assert!(w.joining.is_none() && !w.busy);
        let _ = w.update(Msg::Join);
        let _ = w.update(Msg::Joined(Err("not enough".into())));
        assert!(w.joining.is_none() && !w.busy && w.error.is_some());
    }

    /// What was true earlier is not shown as if it still were.
    #[test]
    fn a_silent_node_and_a_left_page_are_noticed() {
        let mut w = opened();
        for _ in 1..SILENT {
            let _ = w.update(Msg::Status(Err("no answer".into())));
        }
        assert!(w.sync_line().starts_with("Up to date"));
        let _ = w.update(Msg::Status(Err("no answer".into())));
        assert!(w.sync_line().starts_with("The node does not answer"));
        w.page = Page::Network;
        draw(&w, "network-silent");
        let _ = w.update(Msg::Status(Ok(opened().status.unwrap())));
        assert!(w.sync_line().starts_with("Up to date"));

        w.shown = Secrets::generate().words();
        w.reveal = "a typed password".into();
        let _ = w.update(Msg::Go(Page::Overview));
        assert!(w.shown.is_none() && w.reveal.is_empty());
        let _ = w.update(Msg::Shown(Ok(vec!["zoo"])));
        assert!(w.shown.is_none(), "they were asked for on another page");

        let _ = w.update(Msg::Sent(Ok(
            json!({"sent": ["ab"], "warning": "not saved"}),
        )));
        assert_eq!(w.error.as_deref(), Some("Not saved."));
        w.page = Page::Send;
        draw(&w, "sent-warning");
        let _ = w.update(Msg::Published(Ok(json!({"code": "6be41662", "fee": 1}))));
        assert!(w.sent.is_none() && w.preview.is_some(), "shown for review");

        w.address.clear();
        let _ = w.update(Msg::Copy("full"));
        assert!(w.copied.is_none(), "there is nothing to copy");
    }

    /// The address shown is the opened wallet's, whatever file lies beside it.
    #[test]
    fn the_address_comes_from_the_wallet_itself() {
        let _turn = one_password();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = folder("own-address", true);
        let (secrets, other) = (Secrets::generate(), Secrets::generate());
        let locked = secrets.lock(b"address test password").unwrap();
        std::fs::write(dir.join(cli::WALLET), locked).unwrap();
        let other = other.address().unwrap().to_string();
        std::fs::write(dir.join("address.txt"), other).unwrap();
        let mut w = Wallet::at(dir);
        fill(&mut w, "unlock", "address test password");
        let tasks = press(&mut w, "Unlock");
        run(&mut w, tasks, &rt);
        assert!(matches!(w.stage, Stage::Main), "{:?}", w.error);
        assert_eq!(w.address, secrets.address().unwrap().to_string());
    }

    #[test]
    fn every_screen_draws() {
        let mut w = Wallet::at(folder("gate", false));
        draw(&w, "no-network");
        w.stage = Stage::Create;
        w.error = Some("The two passwords differ.".into());
        draw(&w, "create");
        w.error = None;
        w.restoring = true;
        draw(&w, "restore");
        w.restoring = false;
        w.words = Secrets::generate().words().unwrap();
        w.stage = Stage::Created;
        draw(&w, "created");
        let _ = w.update(Msg::Continue);
        let _ = w.update(Msg::Quiz(0, "wrong".into()));
        let _ = w.update(Msg::Confirm);
        draw(&w, "confirm");
        w.stage = Stage::Unlock;
        w.error = None;
        draw(&w, "unlock");
        w.wallets = ["Main", "Everyday", "Holiday fund"]
            .map(|n| (n.to_string(), PathBuf::from(n)))
            .to_vec();
        w.dir = "Holiday fund".into();
        draw(&w, "unlock-one-of-several");
        w.stage = Stage::Create;
        draw(&w, "create-another");
        w.restoring = true;
        w.error = Some("Another wallet has this name.".into());
        draw(&w, "restore-another");
        w.for_exchange = true;
        w.restoring = false;
        w.error = None;
        draw(&w, "create-exchange");
        w.stage = Stage::Wallets;
        draw(&w, "wallets");
        w.wallets = (0..12)
            .map(|n| (format!("Wallet number {n}"), PathBuf::new()))
            .collect();
        w.wallets[1].0 = "W".repeat(LONGEST_NAME);
        draw(&w, "wallets-many");

        let mut w = opened();
        let connecting = Wallet {
            status: None,
            ..opened()
        };
        draw(&connecting, "connecting");
        draw(&w, "overview");
        w.status.as_mut().unwrap()["warnings"] = json!([
            "WARNING slow mining: recent blocks carry 30% of the usual work, so rewriting them is cheaper; payments now need more blocks to be final, and received counts them"
        ]);
        draw(&w, "overview-warning");
        for (page, name) in [
            (Page::Send, "send"),
            (Page::Receive, "receive"),
            (Page::Activity, "activity"),
            (Page::Network, "network"),
        ] {
            w.page = page;
            draw(&w, name);
        }
        w.page = Page::Network;
        w.shown = Secrets::generate().words();
        draw(&w, "network-words");
        w.shown = None;
        w.page = Page::Send;
        w.preview = Some(json!({
            "code": "6be41662", "fee": 100_000, "total": 200_100_000, "tells_exchange_sender": true,
            "to": [{"address": w.address.clone(), "amount": 200_000_000, "exchange": true}],
        }));
        draw(&w, "review");
        w.preview = None;
        w.page = Page::Receive;
        w.published = Some(true);
        draw(&w, "receive-published");
        w.page = Page::Exchange;
        w.status.as_mut().unwrap()["exchange_wallet"] = true.into();
        draw(&w, "exchange-none-paid");
        w.status.as_mut().unwrap()["exchange"] =
            json!({"address": w.short().unwrap().replacen("fr1", "frx1", 1), "customer": 42});
        draw(&w, "exchange");
        w.shared = Some(w.share_folder().join("frith-6Num7YXM.link"));
        draw(&w, "exchange-shared");
        w.page = Page::Send;
        w.sent = Some("7d69263a5faa5a7e7a5a42902cb0cece4430db3a80105aad119624c4".into());
        draw(&w, "sent");
    }

    /// Typing and clicking through the first screen makes a wallet file that opens with
    /// the password typed.
    #[test]
    fn a_wallet_is_made_by_typing_and_clicking() {
        let _turn = one_password();
        let dir = folder("create", true);
        let mut w = Wallet::at(dir.clone());
        assert!(matches!(w.stage, Stage::Create));
        let steps: [(&str, &str); 2] = [
            ("password", "a long test password"),
            ("repeat", "a long test password"),
        ];
        for (field, typed) in steps {
            let mut ui = Simulator::with_size(settings(), (1040.0, 700.0), w.view());
            ui.click(selector::id(field)).unwrap();
            ui.typewrite(typed);
            for m in ui.into_messages().collect::<Vec<_>>() {
                let _ = w.update(m);
            }
        }
        let mut ui = Simulator::with_size(settings(), (1040.0, 700.0), w.view());
        ui.click("Make the wallet").unwrap();
        for m in ui.into_messages().collect::<Vec<_>>() {
            let _ = w.update(m);
        }
        assert!(matches!(w.stage, Stage::Created), "{:?}", w.error);
        let bytes = std::fs::read(dir.join(cli::WALLET)).unwrap();
        let opened = Secrets::unlock(&bytes, b"a long test password");
        let opened = opened.unwrap();
        assert_eq!(opened.words().unwrap(), w.words);
        let wrong = Secrets::unlock(&bytes, b"another password");
        assert!(wrong.is_none());

        // The words are asked back; a wrong one keeps the wallet closed.
        let mut ui = Simulator::with_size(settings(), (1040.0, 700.0), w.view());
        ui.click("I wrote them down").unwrap();
        for m in ui.into_messages().collect::<Vec<_>>() {
            let _ = w.update(m);
        }
        assert!(matches!(w.stage, Stage::Confirm));
        let asked: Vec<usize> = w.quiz.iter().map(|q| q.0).collect();
        for (k, i) in asked.iter().enumerate() {
            let _ = w.update(Msg::Quiz(k, w.words[*i].to_uppercase()));
        }
        let _ = w.update(Msg::Quiz(2, "zzzz".into()));
        let _ = w.update(Msg::Confirm);
        assert!(
            w.error
                .as_deref()
                .unwrap()
                .contains(&format!("Word {}", asked[2] + 1))
        );
        let _ = w.update(Msg::Quiz(
            2,
            w.words[asked[2]][..4.min(w.words[asked[2]].len())].into(),
        ));
        assert_eq!(w.quiz_mistake(), None);

        // The same words restore the same wallet elsewhere, under another password.
        let other = folder("create-restored", true);
        cli::use_password("another long password".into());
        cli::restore_wallet(&other, &w.words.join(" "), "").unwrap();
        let read = |d: &Path| std::fs::read_to_string(d.join("address.txt")).unwrap();
        assert_eq!(read(&other), read(&dir));
        // A passphrase makes them another wallet.
        let third = folder("create-passphrase", true);
        cli::restore_wallet(&third, &w.words.join(" "), "extra words").unwrap();
        assert_ne!(read(&third), read(&dir));
    }

    #[test]
    fn wrong_words_are_refused_with_the_reason() {
        let mut w = Wallet::at(folder("restore", true));
        let _ = w.update(Msg::Restoring(true));
        let _ = w.update(Msg::Password("a long test password".into()));
        let _ = w.update(Msg::Repeat("a long test password".into()));
        let mut words = Secrets::generate().words().unwrap();
        let _ = w.update(Msg::Phrase(words[1..].join(" ")));
        let _ = w.update(Msg::Restore);
        assert_eq!(w.error.as_deref(), Some("Expected 36 words, got 35."));
        words[3] = "bitcoin";
        let _ = w.update(Msg::Phrase(words.join(" ")));
        let _ = w.update(Msg::Restore);
        assert!(w.error.as_deref().unwrap().contains("Word 4, \"bitcoin\""));
        assert!(!w.dir.join(cli::WALLET).exists());
        assert!(matches!(w.stage, Stage::Create));
    }

    #[test]
    fn addresses_end_in_whole_groups() {
        assert_eq!(groups("abcdefghij"), ["abcd", "ef", "ghij"]);
        assert_eq!(groups("abcdefgh"), ["abcd", "efgh"]);
        assert_eq!(groups("abc"), ["abc"]);
        let long = "x".repeat(2233);
        let g = groups(&long);
        assert_eq!((g[0].len(), g[g.len() - 1].len()), (4, 4));
        assert_eq!(g.concat(), long);
    }

    #[test]
    fn short_passwords_and_mismatches_are_refused() {
        let mut w = Wallet::at(folder("refuse", true));
        let _ = w.update(Msg::Password("short".into()));
        let _ = w.update(Msg::Repeat("short".into()));
        let _ = w.update(Msg::Create);
        assert!(w.error.as_deref().unwrap().contains("10 characters"));
        let _ = w.update(Msg::Password("a long test password".into()));
        let _ = w.update(Msg::Repeat("a long test passwore".into()));
        let _ = w.update(Msg::Create);
        assert!(w.error.as_deref().unwrap().contains("differ"));
        assert!(!w.dir.join(cli::WALLET).exists());
    }

    const SIZE: (f32, f32) = (1040.0, 700.0);

    /// Clicks the button labelled `label`, or the field with id `field` and types `typed`,
    /// as a person would, and returns what the wallet asked to run.
    fn press(w: &mut Wallet, label: &str) -> Vec<Task<Msg>> {
        let mut ui = Simulator::with_size(settings(), SIZE, w.view());
        ui.click(label)
            .unwrap_or_else(|e| panic!("no {label:?} to click: {e:?}"));
        let msgs: Vec<Msg> = ui.into_messages().collect();
        msgs.into_iter().map(|m| w.update(m)).collect()
    }
    fn fill(w: &mut Wallet, field: &str, typed: &str) {
        let mut ui = Simulator::with_size(settings(), SIZE, w.view());
        ui.click(selector::id(field.to_string()))
            .unwrap_or_else(|e| panic!("no field {field}: {e:?}"));
        ui.typewrite(typed);
        let msgs: Vec<Msg> = ui.into_messages().collect();
        for m in msgs {
            let _ = w.update(m);
        }
    }
    /// Runs tasks as the window would, handing every message they give back to the wallet.
    fn run(w: &mut Wallet, tasks: Vec<Task<Msg>>, rt: &tokio::runtime::Runtime) {
        use futures::StreamExt;
        let mut queue = tasks;
        while let Some(t) = queue.pop() {
            let Some(stream) = iced_runtime::task::into_stream(t) else {
                continue;
            };
            let out: Vec<Msg> = rt.block_on(
                stream
                    .filter_map(|a| async move {
                        match a {
                            iced_runtime::Action::Output(m) => Some(m),
                            _ => None,
                        }
                    })
                    .collect(),
            );
            for m in out {
                queue.push(w.update(m));
            }
        }
    }

    /// A restore that failed on a wrong word, retried with the words fixed and the password
    /// changed, locks the wallet with the changed password.
    #[test]
    fn a_retry_uses_the_password_typed_last() {
        let _turn = one_password();
        let dir = folder("retry", true);
        let words = words::to_words(&[7; 48], false).join(" ");
        let mut w = Wallet::at(dir.clone());
        press(&mut w, "Restore from secret words");
        fill(&mut w, "phrase", words.rsplit_once(' ').unwrap().0);
        fill(&mut w, "password", "first password typed");
        fill(&mut w, "repeat", "first password typed");
        press(&mut w, "Restore the wallet");
        assert!(w.error.is_some() && !dir.join(cli::WALLET).exists());
        let mut w = Wallet::at(dir.clone());
        press(&mut w, "Restore from secret words");
        fill(&mut w, "phrase", &words);
        fill(&mut w, "password", "second password typed");
        fill(&mut w, "repeat", "second password typed");
        press(&mut w, "Restore the wallet");
        assert!(w.error.is_none(), "{:?}", w.error);
        let bytes = std::fs::read(dir.join(cli::WALLET)).unwrap();
        let opened = Secrets::unlock(&bytes, b"second password typed");
        assert!(
            opened.is_some(),
            "the wallet is locked with the password typed last"
        );
    }

    /// A folder from another network is never used in its place. A test network's can be set
    /// aside whole; a main network's is left alone.
    #[test]
    fn wallets_of_another_network_are_kept_apart() {
        let file = |kind: &str, genesis: u32, seed: &str| {
            format!(
                "network={kind}\nfounder=aa\ncofounder1=bb\ncofounder2=cc\ngenesis_time={genesis}\n{seed}"
            )
        };
        let packed = folder("packed", false).join("network.txt");
        std::fs::write(&packed, file("test", 2, "seed=x\n")).unwrap();
        let dir = folder("networks", false);
        let aside = dir.with_file_name(format!(
            "{}-old-1",
            dir.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&aside);
        std::fs::write(dir.join("network.txt"), file("test", 2, "min_work=1\r\n")).unwrap();
        std::fs::write(dir.join(cli::WALLET), "a wallet").unwrap();
        let mut w = Wallet::at(dir.clone());
        // The same chain with other seeds is the same network.
        w.find_stage(Some(packed.clone()));
        assert!(matches!(w.stage, Stage::Unlock));
        assert_eq!(w.title(), "Frith wallet (test network)");

        std::fs::write(&packed, file("test", 3, "")).unwrap();
        w.find_stage(Some(packed.clone()));
        assert!(matches!(w.stage, Stage::OtherNetwork));
        draw(&w, "other-network");
        press(&mut w, "Set them aside and start new");
        assert!(w.error.is_none(), "{:?}", w.error);
        assert_eq!(std::fs::read(aside.join(cli::WALLET)).unwrap(), b"a wallet");
        w.find_stage(Some(packed.clone()));
        assert!(matches!(w.stage, Stage::Create));

        std::fs::write(dir.join("network.txt"), file("main", 3, "")).unwrap();
        std::fs::write(dir.join(cli::WALLET), "real coins").unwrap();
        w.find_stage(Some(packed));
        assert!(matches!(w.stage, Stage::OtherNetwork));
        assert_eq!(w.title(), "Frith wallet");
        assert!(
            iced_test::simulator(w.view())
                .find("Set them aside and start new")
                .is_err()
        );
        assert!(dir.join(cli::WALLET).exists());
        std::fs::remove_dir_all(aside).unwrap();
    }

    /// Every button on every screen, pressed in the order a person would, with the node's
    /// answers given as it gives them. "Open the folder" is left out: it opens a real window.
    #[test]
    fn every_button_does_what_it_says() {
        let _turn = one_password();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = folder("buttons", false);
        let mut w = Wallet::at(dir.clone());
        assert!(matches!(w.stage, Stage::NoNetwork));
        press(&mut w, "Check again");
        assert!(matches!(w.stage, Stage::NoNetwork));
        std::fs::write(dir.join("network.txt"), "network=test\n").unwrap();
        press(&mut w, "Check again");
        assert!(matches!(w.stage, Stage::Create));

        press(&mut w, "Make the wallet");
        assert!(w.error.as_deref().unwrap().contains("10 characters"));
        press(&mut w, "Restore from secret words");
        assert!(w.restoring && w.error.is_none());
        press(&mut w, "Restore the wallet");
        assert!(w.error.is_some());
        press(&mut w, "Make a new wallet instead");
        assert!(!w.restoring);
        fill(&mut w, "password", "buttons test password");
        fill(&mut w, "repeat", "buttons test password");
        press(&mut w, "Make the wallet");
        assert!(matches!(w.stage, Stage::Created), "{:?}", w.error);
        press(&mut w, "I wrote them down");
        assert!(matches!(w.stage, Stage::Confirm));
        press(&mut w, "Open the wallet");
        assert!(w.error.as_deref().unwrap().starts_with("Word "));
        press(&mut w, "Show the words again");
        assert!(matches!(w.stage, Stage::Created) && w.error.is_none());
        press(&mut w, "I wrote them down");
        let asked: Vec<usize> = w.quiz.iter().map(|q| q.0).collect();
        for (k, i) in asked.iter().enumerate() {
            let word = w.words[*i];
            fill(&mut w, &format!("quiz{k}"), word);
        }
        press(&mut w, "Open the wallet");
        assert!(matches!(w.stage, Stage::Main), "{:?}", w.error);
        assert!(w.words.is_empty(), "the words are forgotten once confirmed");

        // The node here has no real network, so its answers are given as it gives them.
        let address = w.address.clone();
        let _ = w.update(Msg::Status(Ok(opened().status.unwrap())));
        for (label, page) in [
            ("Activity", Page::Activity),
            ("Network", Page::Network),
            ("Overview", Page::Overview),
        ] {
            press(&mut w, label);
            assert!(w.page == page, "{label}");
        }
        // Change from the wallet's own payments is not a payment to it.
        let mut list = opened().received;
        list.push(json!({"amount": 7, "height": 131, "kind": "change"}));
        let _ = w.update(Msg::Received(Ok(Value::Array(list))));
        assert_eq!(w.received.len(), 2);
        let _ = w.update(Msg::Paid(Ok(Value::Array(opened().paid))));
        assert_eq!(w.paid.len(), 1);
        // A failed look at the directory is not an error to show.
        let _ = w.update(Msg::Listed(Err("no answer".into())));
        assert!(w.error.is_none());
        // Send and Receive appear twice on the overview: in the band and in the rail.
        let _ = w.update(Msg::Go(Page::Send));
        fill(&mut w, "to", &address);
        fill(&mut w, "amount", "1.5");
        let tasks = press(&mut w, "Review payment");
        assert!(w.busy && !tasks.is_empty());
        let preview = json!({
            "code": "6be41662", "fee": 100_000, "total": 150_100_000, "tells_exchange_sender": false,
            "to": [{"address": address, "amount": 150_000_000, "exchange": false}],
        });
        let _ = w.update(Msg::Previewed(Ok(preview.clone())));
        assert!(w.preview.is_some() && !w.busy);
        press(&mut w, "Change payment");
        assert!(w.preview.is_none());
        assert_eq!(
            (w.to.as_str(), w.amount.as_str()),
            (address.as_str(), "1.5")
        );
        let _ = w.update(Msg::Previewed(Ok(preview)));
        press(&mut w, "Send payment");
        assert!(w.busy);
        let _ = w.update(Msg::Sent(Ok(json!({"sent": ["ab".repeat(48)]}))));
        assert!(w.sent.is_some() && !w.busy);
        press(&mut w, "New payment");
        assert!(w.sent.is_none() && w.to.is_empty() && w.amount.is_empty());
        let _ = w.update(Msg::Previewed(Err("not enough coins".into())));
        assert!(w.error.is_some());

        let _ = w.update(Msg::Go(Page::Receive));
        let tasks = press(&mut w, "Publish address");
        assert!(!tasks.is_empty());
        press(&mut w, "Copy full address");
        assert_eq!(w.copied, Some("full"));

        let _ = w.update(Msg::Go(Page::Network));
        fill(&mut w, "reveal", "a wrong password");
        let tasks = press(&mut w, "Show the words");
        run(&mut w, tasks, &rt);
        assert_eq!(w.error.as_deref(), Some("Wrong password."));
        fill(&mut w, "reveal", "buttons test password");
        let tasks = press(&mut w, "Show the words");
        run(&mut w, tasks, &rt);
        assert_eq!(w.shown.as_ref().map(Vec::len), Some(36), "{:?}", w.error);
        press(&mut w, "Hide the words");
        assert!(w.shown.is_none());

        // Opening it again: a wrong password is refused, the right one opens it.
        let mut again = Wallet::at(dir.clone());
        assert!(matches!(again.stage, Stage::Unlock));
        fill(&mut again, "unlock", "a wrong password");
        let tasks = press(&mut again, "Unlock");
        run(&mut again, tasks, &rt);
        assert!(matches!(again.stage, Stage::Unlock));
        assert!(again.error.as_deref().unwrap().contains("Wrong password"));
    }

    fn tree(dir: &Path) -> Vec<PathBuf> {
        let mut found = vec![];
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            match f.path().is_dir() {
                true => found.extend(tree(&f.path())),
                false => found.push(f.path()),
            }
        }
        found
    }

    /// Every state of a payment that no block has yet, and the buttons that help it along.
    #[test]
    fn waiting_payments_are_shown_and_can_be_sped_up() {
        let mut w = opened();
        let shows = |w: &Wallet, text: &str| {
            let mut ui = Simulator::with_size(settings(), SIZE, w.view());
            ui.find(text.to_string()).is_ok()
        };
        let row = |tx: &str, state: &str, blocks: Option<u64>| {
            json!({
                "tx": tx.repeat(48), "amount": 700_000_000, "fee": 5_000_000, "time": 1,
                "publishes": false, "state": state, "blocks_before": blocks,
            })
        };
        let list = |rows: Vec<Value>| Msg::Sending(Ok(Value::Array(rows)));
        w.page = Page::Activity;
        let _ = w.update(list(vec![row("aa", "waiting", Some(0))]));
        assert!(shows(&w, "waiting for a block") && !shows(&w, "Speed up"));
        let _ = w.update(list(vec![row("aa", "waiting", Some(4))]));
        assert!(shows(&w, "the network is busy") && shows(&w, "Speed up"));
        let _ = w.update(list(vec![row("aa", "held", None)]));
        assert!(shows(&w, "Waiting to send") && shows(&w, "Speed up"));
        let _ = w.update(list(vec![row("aa", "dropped", None)]));
        assert!(shows(&w, "Not sent") && shows(&w, "Send again"));
        // One signed elsewhere cannot be made again here.
        let mut foreign = row("aa", "held", None);
        foreign["amount"] = Value::Null;
        let _ = w.update(list(vec![foreign]));
        assert!(!shows(&w, "Speed up"));
        let _ = w.update(list(vec![
            row("aa", "dropped", None),
            row("bb", "held", None),
            row("cc", "waiting", Some(4)),
            row("dd", "waiting", Some(0)),
        ]));
        assert_eq!(w.sending[0]["tx"], "dd".repeat(48), "newest first");
        draw(&w, "activity-waiting");
        let _ = w.update(Msg::Sending(Err("no answer".into())));
        assert!(w.sending.len() == 4 && w.error.is_none());

        // Speeding up goes through the same review as every payment.
        let _ = w.update(list(vec![row("cc", "waiting", Some(4))]));
        assert!(!press(&mut w, "Speed up").is_empty() && w.busy);
        let to = Secrets::generate().address().unwrap();
        let preview = |fee: u64, ahead: u64, full: bool, replaces: Option<&str>| {
            json!({
                "code": "6be41662", "fee": fee, "total": 700_000_000 + fee, "next_fee": 9_000_000,
                "blocks_before": ahead, "waits_for_room": full, "replaces": replaces,
                "tells_exchange_sender": false,
                "to": [{
                    "address": to.to_string(), "short": to.short().to_string(),
                    "amount": 700_000_000, "exchange": false, "paid_before": 1,
                }],
            })
        };
        let _ = w.update(Msg::Again(Err("not enough".into())));
        assert!(shows(&w, "Not enough.") && !w.busy, "{:?}", w.error);
        press(&mut w, "Speed up");
        let _ = w.update(Msg::Again(Ok(preview(10_000_000, 0, false, Some("cc")))));
        let once = "This replaces the waiting payment. You pay only once.";
        assert!(w.page == Page::Send && shows(&w, once));
        draw(&w, "review-faster");
        press(&mut w, "Cancel");
        assert!(w.page == Page::Activity && w.preview.is_none());
        let _ = w.update(Msg::Again(Ok(preview(10_000_000, 0, false, Some("cc")))));
        press(&mut w, "Send payment");
        assert!(w.busy);
        let _ = w.update(Msg::Sent(Ok(
            json!({"sent": ["ee".repeat(48)], "waits_for_room": false}),
        )));
        assert!(shows(&w, "Payment sent"));
        press(&mut w, "New payment");

        // A busy network: the review says so, and offers the fee that leads the queue.
        (w.to, w.amount) = (to.to_string(), "7".into());
        let _ = w.update(Msg::Previewed(Ok(preview(5_000_000, 3, false, None))));
        let busy = "The network is busy. This payment may take longer than usual.";
        assert!(shows(&w, busy));
        draw(&w, "review-busy");
        assert!(!press(&mut w, "Use a higher fee: 0.09000000").is_empty() && w.busy);
        let _ = w.update(Msg::Previewed(Ok(preview(9_000_000, 0, false, None))));
        assert!(!shows(&w, "Use a higher fee: 0.09000000"));
        let full = "The network is full. This payment waits until there is room.";
        let _ = w.update(Msg::Previewed(Ok(preview(5_000_000, 5, true, None))));
        assert!(shows(&w, full));
        press(&mut w, "Send payment");
        let _ = w.update(Msg::Sent(Ok(
            json!({"sent": ["ff".repeat(48)], "waits_for_room": true}),
        )));
        assert!(shows(&w, "Waiting to send") && !shows(&w, "Payment sent"));
        draw(&w, "sent-waiting");
    }
    /// The review shows the address in the form it was typed, says whether it was paid
    /// before, and warns about one made to look like another.
    #[test]
    fn the_review_tells_known_new_and_lookalike_addresses_apart() {
        let mut w = opened();
        w.page = Page::Send;
        let to = frith_core::wallet::Secrets::generate().address().unwrap();
        let (long, short) = (to.to_string(), to.short().to_string());
        let preview = |times: u64, like: Option<&str>| {
            json!({
                "code": "6be41662", "fee": 1, "total": 2, "tells_exchange_sender": false,
                "to": [{
                    "address": long, "short": short, "amount": 1, "exchange": false,
                    "paid_before": times, "looks_like": like,
                }],
            })
        };
        let shows = |w: &Wallet, text: &str| {
            let mut ui = Simulator::with_size(settings(), SIZE, w.view());
            ui.find(text.to_string()).is_ok()
        };
        let warning = "This is not fr1abcd…wxyz, which you paid before. It only looks like it, a \
                       common theft. Check the whole address with the recipient.";
        w.preview = Some(preview(0, None));
        assert!(shows(&w, "First payment to this address") && !shows(&w, warning));
        w.preview = Some(preview(3, None));
        assert!(shows(&w, "Paid 3 times before") && !shows(&w, warning));
        w.preview = Some(preview(0, Some("fr1abcd…wxyz")));
        assert!(shows(&w, warning) && shows(&w, "First payment to this address"));
        draw(&w, "lookalike");
        for (typed, other) in [(&long, &short), (&short, &long)] {
            w.to = typed.clone();
            assert!(shows(&w, &typed[typed.len() - 4..]));
            assert!(!shows(&w, &other[other.len() - 4..]));
        }
    }
    /// Several wallets on one computer: each has its own folder, words and password, none
    /// opens with another's, and adding one leaves the others' files as they were.
    #[test]
    fn wallets_stand_alone() {
        let _turn = one_password();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let root = folder("several", true);
        std::fs::write(root.join("bridges.txt"), "").unwrap();
        cli::use_password("password of the main one".into());
        cli::create_wallet(&root, "", Kind::Ordinary).unwrap();
        let main_file = std::fs::read(root.join(cli::WALLET)).unwrap();

        // One wallet: straight to its password, as before.
        let mut w = Wallet::at(root.clone());
        assert!(matches!(w.stage, Stage::Unlock));
        fill(&mut w, "unlock", "half typed");
        press(&mut w, "Wallets");
        assert!(matches!(w.stage, Stage::Wallets));
        press(&mut w, "Add a wallet");
        assert!(matches!(w.stage, Stage::Create) && w.password.is_empty());
        for f in ["password", "repeat"] {
            fill(&mut w, f, "password of the savings");
        }
        press(&mut w, "Make the wallet");
        assert_eq!(w.error.as_deref(), Some("Enter a name."));
        fill(&mut w, "name", "main");
        press(&mut w, "Make the wallet");
        assert_eq!(w.error.as_deref(), Some("Another wallet has this name."));
        let _ = w.update(Msg::Name(" Savings ".into()));
        press(&mut w, "Make the wallet");
        assert!(matches!(w.stage, Stage::Created), "{:?}", w.error);
        let savings = root.join(WALLETS).join("Savings");
        assert!(w.dir == savings && has_wallet(&savings));
        let words = w.words.clone();
        press(&mut w, "I wrote them down");
        for k in 0..3 {
            let word = w.words[w.quiz[k].0];
            fill(&mut w, &format!("quiz{k}"), word);
        }
        press(&mut w, "Open the wallet");
        assert!(matches!(w.stage, Stage::Main), "{:?}", w.error);
        assert_eq!(w.wallet_name(), "Savings");
        assert!(savings.join("network.txt").exists() && savings.join("bridges.txt").exists());
        assert_eq!(std::fs::read(root.join(cli::WALLET)).unwrap(), main_file);

        // Another one, restored from words; the same name again is refused in any case.
        let mut w = Wallet::at(root.clone());
        assert!(matches!(w.stage, Stage::Wallets), "two wallets: a choice");
        press(&mut w, "Add a wallet");
        press(&mut w, "Restore from secret words");
        fill(&mut w, "phrase", &words.join(" "));
        for f in ["password", "repeat"] {
            fill(&mut w, f, "password of the copy");
        }
        fill(&mut w, "name", "SAVINGS");
        press(&mut w, "Restore the wallet");
        assert_eq!(w.error.as_deref(), Some("Another wallet has this name."));
        let _ = w.update(Msg::Name("Copy".into()));
        press(&mut w, "Restore the wallet");
        assert!(matches!(w.stage, Stage::Main), "{:?}", w.error);
        let address = |d: &Path| std::fs::read_to_string(d.join("address.txt")).unwrap();
        assert_eq!(address(&w.dir), address(&savings), "the same words");
        assert_ne!(address(&root), address(&savings));

        // Each opens with its own password only.
        let mut w = Wallet::at(root.clone());
        let names: Vec<&str> = w.wallets.iter().map(|w| w.0.as_str()).collect();
        assert_eq!(names, ["Main", "Copy", "Savings"]);
        press(&mut w, "Savings");
        assert!(matches!(w.stage, Stage::Unlock) && w.dir == savings);
        fill(&mut w, "unlock", "password of the main one");
        let tasks = press(&mut w, "Unlock");
        run(&mut w, tasks, &rt);
        assert!(w.error.as_deref().unwrap().contains("Wrong password"));
        fill(&mut w, "unlock", "x");
        press(&mut w, "Wallets");
        press(&mut w, "Main");
        assert!(w.password.is_empty() && w.error.is_none() && w.dir == root);

        // While a password is being checked, no other wallet can be picked in its place.
        fill(&mut w, "unlock", "password of the main one");
        let _checking = press(&mut w, "Unlock");
        assert!(w.busy);
        press(&mut w, "Wallets");
        assert!(matches!(w.stage, Stage::Unlock));

        // No password or word is left in any file, and nothing outside its own folder.
        for f in tree(&root) {
            let bytes = std::fs::read(&f).unwrap_or_default();
            let has = |t: &str| bytes.windows(t.len()).any(|w| w == t.as_bytes());
            assert!(
                !has("password of the") && !has(&words[..3].join(" ")),
                "{f:?}"
            );
        }
    }

    /// An exchange wallet made in the window: its file and words keep it one, and the file it
    /// makes for the exchange it paid opens for that one alone.
    #[test]
    fn an_exchange_wallet_is_made_and_shared() {
        let _turn = one_password();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let root = folder("exchange", false);
        let zero = "00".repeat(48);
        std::fs::write(
            root.join("network.txt"),
            format!(
                "network=test\nfounder={zero}\ncofounder1={zero}\ncofounder2={zero}\ngenesis_time=1\n"
            ),
        )
        .unwrap();
        let desk = Secrets::generate();
        let deposit = Address {
            exchange: true,
            reference: Some(42u64.to_be_bytes()),
            ..desk.address().unwrap()
        };
        let mut w = Wallet::at(root.clone());
        for f in ["password", "repeat"] {
            fill(&mut w, f, "exchange wallet password");
        }
        press(&mut w, "Exchange wallet");
        assert!(w.for_exchange);
        press(&mut w, "Make the wallet");
        assert!(matches!(w.stage, Stage::Created), "{:?}", w.error);
        let file = std::fs::read(root.join(cli::WALLET)).unwrap();
        let made = Secrets::unlock(&file, b"exchange wallet password").unwrap();
        assert!(made.is_exchange());
        assert!(cli::link_wallet(&root, &root.join("early.link")).is_err());
        let paid = deposit.to_string();
        frith_node::book::remember_exchange(&root, &made.record_key(), &paid).unwrap();

        // As the node reports it.
        w.stage = Stage::Main;
        w.status = opened().status;
        assert!(!w.is_exchange());
        let s = w.status.as_mut().unwrap();
        s["exchange_wallet"] = true.into();
        s["exchange"] = json!({"address": deposit.short().to_string(), "customer": 42});
        press(&mut w, "Exchange");
        assert!(w.page == Page::Exchange);
        let tasks = press(&mut w, "Make the file");
        assert!(w.busy);
        run(&mut w, tasks, &rt);
        assert!(!w.busy && w.error.is_none(), "{:?}", w.error);
        let link = std::fs::read(w.shared.clone().unwrap()).unwrap();
        let read = frith_core::share::Link::open(&desk, &link).unwrap();
        assert_eq!(read.reference, 42u64.to_be_bytes());
        assert!(read.wallet.spend.is_none() && read.wallet.entropy.is_none());
        assert!(frith_core::share::Link::open(&Secrets::generate(), &link).is_none());
        assert!(!w.share_folder().join(cli::WALLET).exists());
        // Asked again, the same file is offered.
        let again = vec![w.update(Msg::Share)];
        run(&mut w, again, &rt);
        assert!(w.error.is_none(), "{:?}", w.error);

        // Its words restore an exchange wallet, and an ordinary wallet's an ordinary one.
        cli::use_password("exchange wallet password".into());
        let other = folder("exchange-restored", true);
        cli::restore_wallet(&other, &w.words.join(" "), "").unwrap();
        let file = std::fs::read(other.join(cli::WALLET)).unwrap();
        let back = Secrets::unlock(&file, b"exchange wallet password").unwrap();
        assert!(back.is_exchange() && back.address() == made.address());
        let third = folder("exchange-ordinary", true);
        let plain = Secrets::generate().words().unwrap().join(" ");
        cli::restore_wallet(&third, &plain, "").unwrap();
        let file = std::fs::read(third.join(cli::WALLET)).unwrap();
        let back = Secrets::unlock(&file, b"exchange wallet password").unwrap();
        assert!(!back.is_exchange());
    }

    #[test]
    fn wallet_names_are_safe_folder_names() {
        let have = vec![("Été".to_string(), PathBuf::new())];
        for good in [
            "Savings",
            "Holiday fund",
            "a-b_c 2",
            "Ünlü",
            "com10",
            "console",
        ] {
            assert_eq!(name_problem(good, &have), None, "{good}");
        }
        let long = "x".repeat(LONGEST_NAME + 1);
        for bad in [
            "", "..", ".", "a/b", "a\\b", "C:", "a.b", "a\0", "a\nb", "MAIN", "été", "Con", "LPT1",
            "com¹", &long,
        ] {
            assert!(name_problem(bad, &have).is_some(), "{bad:?}");
        }
    }

    #[test]
    fn switching_reopens_this_program_at_the_list() {
        let root = folder("switch", true);
        let c = switch(&root).unwrap();
        assert_eq!(c.get_program(), std::env::current_exe().unwrap());
        let args = c.get_args().map(|a| a.to_string_lossy().into_owned());
        assert_eq!(options(args), (root, true));
        assert_eq!(options(std::iter::empty()), (cli::data_dir(), false));
    }

    /// The wallet against the real test network, as in the window: make a wallet, sync,
    /// wait for a payment to it, pay part back, publish the short address. Set
    /// FRITH_WALLET_LIVE to an empty folder holding network.txt; the address to pay is
    /// written to address.txt there.
    #[test]
    #[ignore]
    fn live_on_the_test_network() {
        let _turn = one_password();
        let Some(dir) = std::env::var_os("FRITH_WALLET_LIVE").map(PathBuf::from) else {
            return;
        };
        let back = std::env::var("FRITH_WALLET_PAY_BACK").expect("address to pay back");
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut w = Wallet::at(dir.clone());
        fill(&mut w, "password", "live test password");
        fill(&mut w, "repeat", "live test password");
        press(&mut w, "Make the wallet");
        std::fs::write(dir.join("words.txt"), w.words.join(" ")).unwrap();
        press(&mut w, "I wrote them down");
        for k in 0..3 {
            let word = w.words[w.quiz[k].0];
            fill(&mut w, &format!("quiz{k}"), word);
        }
        press(&mut w, "Open the wallet");
        assert!(matches!(w.stage, Stage::Main), "{:?}", w.error);
        let log = |m: String| eprintln!("[live] {m}");
        let tick = |w: &mut Wallet| {
            let t = w.update(Msg::Tick);
            run(w, vec![t], &rt);
            if let Some(why) = w.stopped.lock().unwrap().clone() {
                panic!("node stopped: {why}");
            }
        };
        let wait = |w: &mut Wallet, what: &str, done: &dyn Fn(&Wallet) -> bool| {
            let start = Instant::now();
            while !done(w) {
                assert!(
                    start.elapsed() < Duration::from_secs(3600),
                    "waited an hour for {what}"
                );
                std::thread::sleep(Duration::from_secs(3));
                tick(w);
            }
            log(format!("{what} after {} s", start.elapsed().as_secs()));
        };
        wait(&mut w, "sync", &|w| {
            w.status
                .as_ref()
                .is_some_and(|s| s["synced"].as_bool() == Some(true))
        });
        std::fs::write(dir.join("ready.txt"), "").unwrap();
        wait(&mut w, "a spendable payment", &|w| {
            w.status
                .as_ref()
                .is_some_and(|s| number(s, "spendable") > 0)
        });
        draw(&w, "live-overview");
        let _ = w.update(Msg::Go(Page::Activity));
        draw(&w, "live-activity");
        assert!(
            !w.received.is_empty() || {
                tick(&mut w);
                tick(&mut w);
                tick(&mut w);
                tick(&mut w);
                tick(&mut w);
                !w.received.is_empty()
            }
        );

        let _ = w.update(Msg::Go(Page::Send));
        fill(&mut w, "to", &back);
        fill(&mut w, "amount", "0.5");
        let tasks = press(&mut w, "Review payment");
        run(&mut w, tasks, &rt);
        assert!(w.preview.is_some(), "{:?}", w.error);
        log(format!("preview {}", w.preview.as_ref().unwrap()));
        draw(&w, "live-review");
        let tasks = press(&mut w, "Send payment");
        run(&mut w, tasks, &rt);
        assert!(w.sent.is_some(), "{:?}", w.error);
        log(format!("sent {}", w.sent.as_ref().unwrap()));
        draw(&w, "live-sent");
        std::fs::write(dir.join("sent.txt"), w.sent.clone().unwrap()).unwrap();

        let _ = w.update(Msg::Go(Page::Network));
        draw(&w, "live-network");
    }
}
