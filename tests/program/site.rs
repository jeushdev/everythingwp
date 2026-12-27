//! A small web server for each test, and the program run against it.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static COUNT: AtomicUsize = AtomicUsize::new(0);

pub struct Site {
    pub port: u16,
    pub seen: Arc<Mutex<Vec<String>>>,
}

/// Starts a server. The closure gets the path and the connection, and answers however it likes.
pub fn site(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Site {
    site_that_reads(move |head, stream| answer(path_of(head), stream))
}

fn path_of(head: &str) -> &str {
    head.split(' ').nth(1).unwrap_or("/")
}

/// The same, for answers that depend on the headers too. The closure gets the whole request.
pub fn site_that_reads(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Site {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(vec![]));
    let (log, answer) = (seen.clone(), Arc::new(answer));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (log, answer) = (log.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut head = vec![];
                let mut buf = [0u8; 2048];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                log.lock().unwrap().push(path_of(&text).to_string());
                answer(&text, &mut stream);
            });
        }
    });
    Site { port, seen }
}

pub fn send(s: &mut TcpStream, head: &str, body: &[u8]) {
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{head}\r\n", body.len());
    let _ = s.write_all(body);
}

pub fn page(s: &mut TcpStream, body: &str) {
    send(s, "Content-Type: text/html\r\n", body.as_bytes());
}

pub struct Run {
    pub out: Output,
    pub dir: PathBuf,
    pub took: Duration,
}

impl Run {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.out.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.out.stdout)))
    }
    pub fn code(&self) -> i32 {
        self.out.status.code().unwrap()
    }
    pub fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }
}

/// A folder of its own for each run, so nobody's real settings are read or changed.
pub fn new_home() -> PathBuf {
    let n = COUNT.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("ewp-test-{}-{n}", std::process::id()))
}

pub fn run(args: &[&str]) -> Run {
    run_env(args, &[])
}

pub fn run_env(args: &[&str], env: &[(&str, String)]) -> Run {
    let home = new_home();
    let dir = home.join("out");
    let mut c = command(&home, args);
    c.envs(env.iter().map(|(k, v)| (k, v)));
    if args[0] == "audit" {
        c.arg("--json").arg("--out").arg(&dir);
    }
    let start = Instant::now();
    Run { out: c.output().unwrap(), dir, took: start.elapsed() }
}

/// The program with its settings and audits in this folder, and nothing taken from outside.
pub fn command(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_everythingwp"));
    c.args(args).env("EVERYTHINGWP_HOME", home).stdin(Stdio::null());
    c.env_remove("EVERYTHINGWP_PROXY").env_remove("EVERYTHINGWP_GOOGLE_KEY");
    c
}

pub fn audit(site: &Site, path: &str) -> Run {
    run(&["audit", &format!("http://127.0.0.1:{}{path}", site.port), "--allow-private"])
}
