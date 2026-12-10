//! Starting the browser for a test, the pages it shows, and the requests of its automation channel.

use std::{
    collections::HashMap,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// How long a test waits for something before it fails.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A server of the test's pages, on a port of its own, until it is dropped.
pub struct Pages {
    port: u16,
}

impl Pages {
    /// Serves each page at its path, as `/form.html`.
    pub fn serve(pages: &[(&str, &str)]) -> Self {
        let pages: Arc<HashMap<String, String>> = Arc::new(
            pages
                .iter()
                .map(|(path, html)| (path.to_string(), html.to_string()))
                .collect(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the pages");
        let port = listener.local_addr().expect("the port").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let pages = pages.clone();
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut reader = BufReader::new(stream.try_clone().expect("the connection"));
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).is_err() {
                        return;
                    }
                    // NB: The headers are read and ignored, so that the browser sees its whole request taken.
                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                            break;
                        }
                    }
                    let path = request_line.split_whitespace().nth(1).unwrap_or("/");
                    let path = path.split('?').next().unwrap_or(path);
                    let (status, body) = match pages.get(path) {
                        Some(body) => ("200 OK", body.as_str()),
                        None => ("404 Not Found", ""),
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).ok();
                    let mut rest = Vec::new();
                    reader.read_to_end(&mut rest).ok();
                });
            }
        });
        Self { port }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://localhost:{}{path}", self.port)
    }
}

/// The browser, running for a test with a profile of its own, until it is dropped.
pub struct Browser {
    child: Child,
    connection: BufReader<UnixStream>,
    next_id: u64,
    _directory: tempfile::TempDir,
    _socket_directory: tempfile::TempDir,
    log: PathBuf,
}

impl Browser {
    /// Starts the browser on the URLs, and waits until it shows them.
    pub fn start(urls: &[String]) -> Self {
        let directory = tempfile::tempdir().expect("a directory for the test");
        // NB: A Unix socket's path has at most 104 bytes on macOS, which the temporary directory's path can use up.
        let socket_directory = tempfile::Builder::new()
            .prefix("zb")
            .tempdir_in("/tmp")
            .expect("a directory for the socket");
        let socket = socket_directory.path().join("a.sock");
        let home = directory.path().join("home");
        std::fs::create_dir_all(&home).expect("a home directory");
        let log = directory.path().join("zadybird.log");
        let child = Command::new(env!("CARGO_BIN_EXE_zadybird"))
            .args(urls)
            .env("ZADYBIRD_AUTOMATION_SOCKET", &socket)
            .env("ZADYBIRD_PROFILE_DIR", directory.path().join("profile"))
            .env("HOME", &home)
            // NB: The page's frames are copied, so that they don't depend on the window being on screen.
            .env("ZADYBIRD_COPY_FRAMES", "1")
            .env("RUST_LOG", "info")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&log).expect("the log"))
            .spawn()
            .expect("the browser starts");

        let started = Instant::now();
        let stream = loop {
            if let Ok(stream) = UnixStream::connect(&socket) {
                break stream;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "the browser didn't open its automation channel:\n{}",
                std::fs::read_to_string(&log).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(100));
        };
        let mut browser = Self {
            child,
            connection: BufReader::new(stream),
            next_id: 1,
            _directory: directory,
            _socket_directory: socket_directory,
            log,
        };
        let count = urls.len().max(1);
        browser.wait_for("the pages to load", |state| {
            let tabs = state["tabs"].as_array().map(Vec::len).unwrap_or_default();
            tabs >= count
                && state["tabs"]
                    .as_array()
                    .is_some_and(|tabs| tabs.iter().all(|tab| tab["loading"] == false))
        });
        browser
    }

    /// Sends a request, and returns its reply, failing the test when the browser says the request failed.
    pub fn request(&mut self, request: Value) -> Value {
        let description = request.to_string();
        match self.try_request(request) {
            Ok(reply) => reply,
            Err(error) => panic!("{description} failed: {error}\n{}", self.log_tail()),
        }
    }

    /// Sends a request, and returns its reply, or the error that the browser answered with.
    fn try_request(&mut self, mut request: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        request["id"] = json!(id);
        let stream = self.connection.get_mut();
        writeln!(stream, "{request}").expect("the browser takes the request");
        let mut line = String::new();
        self.connection
            .read_line(&mut line)
            .expect("the browser replies");
        let reply: Value = serde_json::from_str(&line).unwrap_or_else(|error| {
            panic!(
                "the reply {line:?} isn't JSON: {error}\n{}",
                self.log_tail()
            )
        });
        assert_eq!(reply["id"], json!(id), "the reply is for another request");
        if reply["ok"] == true {
            Ok(reply)
        } else {
            Err(reply["error"].as_str().unwrap_or_default().to_owned())
        }
    }

    pub fn state(&mut self) -> Value {
        self.request(json!({ "op": "state" }))
    }

    /// Waits until the window's state is as `done` says, and returns it.
    pub fn wait_for(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let started = Instant::now();
        loop {
            // NB: The window may not have opened yet, as just after the browser starts.
            let state = match self.try_request(json!({ "op": "state" })) {
                Ok(state) => state,
                Err(error) if error == "no browser window is open" => Value::Null,
                Err(error) => panic!("state failed: {error}\n{}", self.log_tail()),
            };
            if !state.is_null() && done(&state) {
                return state;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out waiting for {what}: {state:#}\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Runs the script in the active tab's page, and returns what it came to.
    pub fn eval(&mut self, script: &str) -> Value {
        self.request(json!({ "op": "eval", "script": script }))["value"].clone()
    }

    /// Waits until the script comes to the value.
    pub fn wait_for_eval(&mut self, script: &str, value: Value) {
        let started = Instant::now();
        loop {
            let got = self.eval(script);
            if got == value {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out waiting for {script} to be {value}, not {got}\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Clicks the element of the active tab's page that the CSS selector picks.
    pub fn click_page(&mut self, selector: &str) {
        self.request(json!({ "op": "click_page", "selector": selector }));
    }

    pub fn action(&mut self, name: &str) {
        self.request(json!({ "op": "action", "name": name }));
    }

    pub fn answer(&mut self, prompt: &str, extra: Value) {
        let mut request = json!({ "op": "answer", "prompt": prompt });
        if let (Value::Object(request), Value::Object(extra)) = (&mut request, extra) {
            request.extend(extra);
        }
        self.request(request);
    }

    pub fn active_tab(&mut self) -> Value {
        let state = self.state();
        let active = state["active_tab"].clone();
        state["tabs"]
            .as_array()
            .and_then(|tabs| tabs.iter().find(|tab| tab["id"] == active).cloned())
            .expect("a tab is active")
    }

    /// The end of the browser's log, for a failure to show.
    fn log_tail(&self) -> String {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = log.lines().collect();
        let tail = lines[lines.len().saturating_sub(30)..].join("\n");
        format!("The end of the browser's log:\n{tail}")
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // NB: SIGTERM lets the engine end its helper processes.
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: The process is the browser this test started.
        unsafe { kill(self.child.id() as i32, 15) };
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.child.kill().ok();
        self.child.wait().ok();
    }
}
