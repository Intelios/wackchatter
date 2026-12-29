//! What tests of the whole engine stand on: a window with nobody at it, and a provider that says
//! what it is told to, when it is told to.
#![allow(dead_code, reason = "every test file uses its own part of this")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use wackchatter_engine::{Act, Command, Engine, Folders, Outside, Transcript, View};
use wackchatter_library::{Library, Whereabouts, sample};
use wackchatter_story::chat::Chat;

/// Long enough for a machine with other things to do.
const PATIENCE: Duration = Duration::from_secs(20);

pub struct Window {
    pub engine: Engine,
    woken: Receiver<()>,
    seen: u64,
    pub view: View,
}

impl Window {
    pub fn new() -> Self {
        Self::with(Folders::default())
    }

    pub fn with(folders: Folders) -> Self {
        let (wake, woken) = channel();
        let engine = Engine::start(folders, move || _ = wake.send(()));
        Self { engine, woken, seen: 0, view: View::default() }
    }

    /// Waits until the view is what a test is after.
    pub fn until(&mut self, ready: impl Fn(&View) -> bool) -> &View {
        while !ready(&self.view) {
            self.woken.recv_timeout(PATIENCE).expect("the engine went quiet");
            if let Some((number, view)) = self.engine.newer(self.seen) {
                assert!(number > self.seen);
                (self.seen, self.view) = (number, view);
            }
        }
        &self.view
    }

    /// The same for the chat on screen.
    pub fn until_chat(&mut self, ready: impl Fn(&Transcript) -> bool) -> Arc<Transcript> {
        self.until(|view| view.chat.as_ref().is_some_and(|chat| ready(chat))).chat.clone().unwrap()
    }

    pub fn chat(&mut self, id: &str) -> Arc<Transcript> {
        self.engine.send(Command::OpenChat(id.into()));
        self.until_chat(|chat| *chat.chat == *id)
    }

    /// Does something in the chat on screen.
    pub fn act(&self, act: Act) {
        let chat = Arc::clone(&self.view.chat.as_ref().unwrap().chat);
        self.engine.send(Command::Chat { chat, act });
    }
}

pub fn library() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    sample::write(&folder.path().join("library"), false).unwrap();
    folder
}

/// A made-up library whose chats are answered by a provider in the test.
pub struct Home {
    pub folder: TempDir,
    pub provider: Provider,
}

pub const KEY: &str = "sk-nobody-may-see-this";

impl Home {
    /// `settings` are laid over the made-up library's.
    pub fn new(settings: &Value) -> Self {
        let (folder, provider) = (library(), Provider::new());
        let root = folder.path().join("library");
        change(
            &root.join("settings.json"),
            &json!({
                "connections": [{ "id": "here", "name": "Here", "provider": "custom", "baseUrl": provider.address }],
                "models": { "chat": { "connectionId": "here", "modelId": "made/up" } },
            }),
        );
        change(&root.join("settings.json"), settings);
        std::fs::write(root.join("secrets.json"), json!({ "here": KEY }).to_string()).unwrap();
        Self { folder, provider }
    }

    pub fn folders(&self) -> Folders {
        // Nobody outside the test is ever asked anything.
        let nearby = vec![("Next door".to_owned(), self.provider.address.clone())];
        let outside = Outside { almanac: Some(self.provider.address.clone()), nearby, ..Outside::default() };
        let at = |name: &str| Some(self.folder.path().join(name));
        let place = Some(Whereabouts::new(self.root(), at("library.json")));
        Folders { cache: at("cache"), usage: at("home"), place, older: None, outside }
    }

    pub fn root(&self) -> PathBuf {
        self.folder.path().join("library")
    }

    /// A chat as it is on the disk.
    pub fn stored(&self, chat: &str) -> Chat {
        Library::open(self.root()).unwrap().chats().unwrap().get(chat).unwrap().unwrap()
    }

    /// The same, once it is what a test is after. What is on screen is there a moment earlier.
    pub fn stored_when(&self, chat: &str, ready: impl Fn(&Chat) -> bool) -> Chat {
        let start = Instant::now();
        loop {
            let stored = self.stored(chat);
            if ready(&stored) {
                return stored;
            }
            assert!(start.elapsed() < PATIENCE, "it was never written down");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The settings as they are on the disk.
    pub fn settings(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.root().join("settings.json")).unwrap()).unwrap()
    }

    /// Every line of the usage log.
    pub fn usage(&self) -> Vec<Value> {
        let months = std::fs::read_dir(self.folder.path().join("home/usage/v2")).into_iter().flatten().flatten();
        let files = months.flat_map(|month| std::fs::read_dir(month.path()).unwrap().flatten());
        files
            .flat_map(|file| {
                let text = std::fs::read_to_string(file.path()).unwrap();
                text.lines().map(|line| serde_json::from_str(line).unwrap()).collect::<Vec<Value>>()
            })
            .collect()
    }
}

/// The same with a window on it.
pub struct Desk {
    home: Home,
    pub window: Window,
}

impl Deref for Desk {
    type Target = Home;

    fn deref(&self) -> &Home {
        &self.home
    }
}

impl DerefMut for Desk {
    fn deref_mut(&mut self) -> &mut Home {
        &mut self.home
    }
}

impl Desk {
    /// Opens it on `chat`.
    pub fn new(chat: &str, settings: &Value) -> Self {
        Self::at(Home::new(settings), chat)
    }

    /// The same for one that something was done to already.
    pub fn at(home: Home, chat: &str) -> Self {
        let mut desk = Self { window: Window::with(home.folders()), home };
        desk.open(chat);
        desk
    }

    fn open(&mut self, chat: &str) {
        self.window.engine.send(Command::OpenLibrary(self.home.root()));
        self.window.chat(chat);
        self.window.until(|view| !view.chats.is_empty());
    }

    /// Quits, and starts again on the same library.
    pub fn restart(&mut self, chat: &str) {
        self.window = Window::with(self.home.folders());
        self.open(chat);
    }
}

/// Lays some settings over a file's.
pub fn change(file: &Path, change: &Value) {
    let mut json: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    json.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    std::fs::write(file, json.to_string()).unwrap();
}

/// A provider on this machine.
pub struct Provider {
    pub address: String,
    requests: Receiver<Asked>,
}

/// A request, and the way to answer it.
pub struct Asked {
    pub head: String,
    pub body: Value,
    socket: TcpStream,
    begun: bool,
}

impl Provider {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tell, requests) = channel();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                if tell.send(read(socket.unwrap())).is_err() {
                    return;
                }
            }
        });
        Self { address, requests }
    }

    #[track_caller]
    pub fn asked(&self) -> Asked {
        self.requests.recv_timeout(PATIENCE).expect("nothing was asked")
    }

    pub fn is_idle(&self) -> bool {
        self.requests.recv_timeout(Duration::from_millis(100)).is_err()
    }
}

fn read(socket: TcpStream) -> Asked {
    let mut lines = BufReader::new(socket.try_clone().unwrap());
    let (mut head, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        lines.read_line(&mut line).unwrap();
        if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = size.trim().parse().unwrap();
        }
        if line.trim().is_empty() {
            break;
        }
        head += &line;
    }
    let mut body = vec![0; length];
    lines.read_exact(&mut body).unwrap();
    let body = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
    Asked { head, body, socket, begun: false }
}

impl Asked {
    /// The last thing that was said as `role`. A preset can have prompts of its own after it.
    pub fn last(&self, role: &str) -> &str {
        let said = self.body["messages"].as_array().unwrap();
        said.iter().rfind(|message| message["role"] == role).unwrap()["content"].as_str().unwrap()
    }

    pub fn send(&mut self, event: &Value) {
        if !std::mem::replace(&mut self.begun, true) {
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
            self.socket.write_all(head.as_bytes()).unwrap();
        }
        self.socket.write_all(format!("data: {event}\n\n").as_bytes()).unwrap();
    }

    pub fn say(&mut self, text: &str) {
        self.send(
            &json!({ "id": "x", "model": "made/up-2", "choices": [{ "index": 0, "delta": { "content": text } }] }),
        );
    }

    pub fn think(&mut self, text: &str) {
        self.send(&json!({ "choices": [{ "index": 0, "delta": { "reasoning": text } }] }));
    }

    /// Begins to call a tool, or goes on with the arguments of the one that has no name now.
    pub fn call(&mut self, tool: &str, arguments: &str) {
        let mut call = json!({ "index": 0, "function": { "arguments": arguments } });
        if !tool.is_empty() {
            (call["id"], call["function"]["name"]) = (format!("call-{tool}").into(), tool.into());
        }
        self.send(&json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [call] } }] }));
    }

    /// Ends the reply, with a count of 1,000 tokens in, 900 of them from the cache, and 40 out.
    pub fn end(mut self, reason: &str) {
        self.send(&json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }] }));
        self.send(&json!({ "choices": [], "usage": {
            "prompt_tokens": 1000, "completion_tokens": 40, "prompt_tokens_details": { "cached_tokens": 900 },
            "completion_tokens_details": { "reasoning_tokens": 12 }
        } }));
        self.socket.write_all(b"data: [DONE]\n\n").unwrap();
    }

    /// Answers something other than a chat.
    pub fn give(mut self, body: &Value) {
        let body = body.to_string();
        let head = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n", body.len());
        self.socket.write_all(format!("{head}connection: close\r\n\r\n{body}").as_bytes()).unwrap();
    }

    pub fn refuse(self, status: &str, why: &str) {
        self.decline(status, "", why);
    }

    /// Fails in a way that may pass, and says after how many seconds to ask again.
    pub fn busy(self, seconds: u32) {
        self.decline("503 Service Unavailable", &format!("retry-after: {seconds}\r\n"), "Overloaded.");
    }

    fn decline(mut self, status: &str, more: &str, why: &str) {
        let body = json!({ "error": { "message": why } }).to_string();
        let length = body.len();
        let head = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {length}\r\n{more}");
        self.socket.write_all(format!("{head}connection: close\r\n\r\n{body}").as_bytes()).unwrap();
    }

    /// Waits until whoever asked has hung up.
    pub fn hung_up(mut self) -> bool {
        self.socket.set_read_timeout(Some(PATIENCE)).unwrap();
        matches!(self.socket.read(&mut [0; 1]), Ok(0)) || self.socket.write_all(b" ").is_err()
    }
}
