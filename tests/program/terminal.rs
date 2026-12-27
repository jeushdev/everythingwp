//! Runs the program in a real terminal, where it asks questions, and types the answers.

use crate::site::{new_home, page, site};
use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Terminal {
    pub home: PathBuf,
    shown: Arc<Mutex<Vec<u8>>>,
    keys: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    read_to: usize,
}

impl Terminal {
    pub fn start(args: &[&str], env: &[(&str, &str)]) -> Terminal {
        let home = new_home();
        // Nothing in this folder, so the program can't open the browser of whoever runs the tests.
        let empty = home.join("no-programs");
        std::fs::create_dir_all(&empty).unwrap();
        let pair = native_pty_system().openpty(PtySize { rows: 50, cols: 200, ..Default::default() }).unwrap();
        let mut c = CommandBuilder::new(env!("CARGO_BIN_EXE_everythingwp"));
        c.args(args);
        c.env("EVERYTHINGWP_HOME", &home);
        c.env("PATH", &empty);
        c.env_remove("EVERYTHINGWP_PROXY");
        c.env_remove("EVERYTHINGWP_GOOGLE_KEY");
        for (k, v) in env {
            c.env(k, v);
        }
        let child = pair.slave.spawn_command(c).unwrap();
        let shown = Arc::new(Mutex::new(vec![]));
        let (mut screen, copy) = (pair.master.try_clone_reader().unwrap(), shown.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = screen.read(&mut buf) {
                copy.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        Terminal { home, shown, keys: pair.master.take_writer().unwrap(), child, read_to: 0 }
    }

    /// Everything on the screen so far.
    pub fn screen(&self) -> String {
        String::from_utf8_lossy(&self.shown.lock().unwrap()).into_owned()
    }

    /// Waits for a question that hasn't been answered yet, then types the answer.
    pub fn answer(&mut self, question: &str, answer: &str) {
        let start = Instant::now();
        loop {
            let screen = self.screen();
            if let Some(i) = screen.get(self.read_to..).and_then(|new| new.find(question)) {
                self.read_to += i + question.len();
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "never asked “{question}”:\n{screen}");
            std::thread::sleep(Duration::from_millis(20));
        }
        // The program hides what is typed a moment after it asks.
        std::thread::sleep(Duration::from_millis(200));
        self.keys.write_all(format!("{answer}\r").as_bytes()).unwrap();
        self.keys.flush().unwrap();
    }

    /// Waits for the program to end. Gives its exit code and the whole screen.
    pub fn end(&mut self) -> (u32, String) {
        let code = self.child.wait().unwrap().exit_code();
        std::thread::sleep(Duration::from_millis(200));
        (code, self.screen())
    }
}

#[test]
fn a_person_is_asked_a_few_questions_and_gets_a_report() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let mut t = Terminal::start(&[], &[]);
    t.answer("Website address", "not an address");
    t.answer("Website address", &format!("http://127.0.0.1:{}", s.port));
    t.answer("inside your own network", "yes");
    t.answer("Other pages", "/a /b /c /d /e");
    t.answer("Other pages", "/cart/");
    t.answer("Type 1, 2, 3 or 4", "9");
    t.answer("Type 1, 2, 3 or 4", "2");
    t.answer("The saved Status page", "/no/such/file");
    t.answer("The saved Status page", "");
    t.answer("The Info text", "");
    t.answer("client's name", "Riverside Bakery");
    t.answer("Press Enter to finish", "");
    let (code, screen) = t.end();
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("There's no file at /no/such/file."), "{screen}");
    assert!(screen.contains("No clear speed problem was found"), "{screen}");
    let folder = std::fs::read_dir(t.home.join("audits").join(format!("127.0.0.1-{}", s.port))).unwrap();
    let report = folder.flatten().next().unwrap().path().join("report.html");
    assert!(std::fs::read_to_string(report).unwrap().contains("Riverside Bakery"));
}
