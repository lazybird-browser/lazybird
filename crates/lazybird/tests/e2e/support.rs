#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    collections::HashMap,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
#[cfg(windows)]
use uds_windows::UnixStream;

pub const TIMEOUT: Duration = Duration::from_secs(20);

/// The variable that names the user's home directory.
const HOME_VARIABLE: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// The user name and password that the pages under `/private/` take.
pub const PRIVATE_USER: (&str, &str) = ("alice", "secret");
/// `Basic` and the base64 of `alice:secret`.
const PRIVATE_AUTHORIZATION: &str = "basic YWxpY2U6c2VjcmV0";

pub struct Pages {
    port: u16,
    requests: Arc<Mutex<Vec<PageRequest>>>,
}

#[derive(Clone, Debug)]
pub struct PageRequest {
    /// The path with its query string.
    pub target: String,
    /// The `Cookie` header, or an empty string.
    pub cookies: String,
    /// The `Cache-Control` header, or an empty string.
    pub cache_control: String,
}

impl Pages {
    /// Each page has a path, for example `/form.html`. The server ignores a query string. A page under `/private/` asks
    /// for the user name and password of [`PRIVATE_USER`]. A path under `/moved/` redirects to the path after it.
    pub fn serve(pages: &[(&str, &str)]) -> Self {
        Self::serve_with_files(pages, &[])
    }

    /// `files` are served as they are, with the content type of their extension.
    pub fn serve_with_files(pages: &[(&str, &str)], files: &[(&str, &[u8])]) -> Self {
        let pages: Arc<HashMap<String, (&'static str, Vec<u8>)>> = Arc::new(
            pages
                .iter()
                .map(|(path, html)| {
                    (
                        path.to_string(),
                        ("text/html; charset=utf-8", html.as_bytes().to_vec()),
                    )
                })
                .chain(files.iter().map(|(path, bytes)| {
                    let content_type = match path.rsplit_once('.').map(|(_, extension)| extension) {
                        Some("webm") => "video/webm",
                        _ => "application/octet-stream",
                    };
                    (path.to_string(), (content_type, bytes.to_vec()))
                }))
                .collect(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the pages");
        let port = listener.local_addr().expect("the port").port();
        let requests: Arc<Mutex<Vec<PageRequest>>> = Arc::default();
        let log = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let pages = pages.clone();
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut reader = BufReader::new(stream.try_clone().expect("the connection"));
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).is_err() {
                        return;
                    }
                    // The server reads all the headers before it replies. Then the browser sees that the server took
                    // the whole request.
                    let mut signed_in = false;
                    let mut cookies = String::new();
                    let mut cache_control = String::new();
                    loop {
                        let mut header = String::new();
                        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                            break;
                        }
                        let header = header.trim().to_ascii_lowercase();
                        if let Some(value) = header.strip_prefix("cookie:") {
                            cookies = value.trim().to_owned();
                        }
                        if let Some(value) = header.strip_prefix("cache-control:") {
                            cache_control = value.trim().to_owned();
                        }
                        signed_in |= header.strip_prefix("authorization:").is_some_and(|value| {
                            value.trim() == PRIVATE_AUTHORIZATION.to_ascii_lowercase()
                        });
                    }
                    let path = request_line.split_whitespace().nth(1).unwrap_or("/");
                    log.lock().expect("the requests").push(PageRequest {
                        target: path.to_owned(),
                        cookies,
                        cache_control,
                    });
                    let path = path.split('?').next().unwrap_or(path);
                    let (status, content_type, body) = match pages.get(path) {
                        Some(_) if path.starts_with("/private/") && !signed_in => {
                            ("401 Unauthorized", "text/html", &[][..])
                        }
                        Some((content_type, body)) => ("200 OK", *content_type, body.as_slice()),
                        None if path.starts_with("/moved/") => ("302 Found", "text/html", &[][..]),
                        None => ("404 Not Found", "text/html", &[][..]),
                    };
                    let location = match path.strip_prefix("/moved") {
                        Some(target) if status.starts_with("302") => {
                            format!("Location: {target}\r\n")
                        }
                        _ => String::new(),
                    };
                    let challenge = if status.starts_with("401") {
                        "WWW-Authenticate: Basic realm=\"Lazybird\"\r\n"
                    } else {
                        ""
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\n{challenge}{location}Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(head.as_bytes()).ok();
                    stream.write_all(body).ok();
                    let mut rest = Vec::new();
                    reader.read_to_end(&mut rest).ok();
                });
            }
        });
        Self { port, requests }
    }

    /// The first request for this path and query string, if the browser made one.
    pub fn request_for(&self, target: &str) -> Option<PageRequest> {
        let requests = self.requests.lock().expect("the requests");
        requests
            .iter()
            .find(|request| request.target == target)
            .cloned()
    }

    /// The requests for this path and query string, the oldest first.
    pub fn requests_for(&self, target: &str) -> Vec<PageRequest> {
        let requests = self.requests.lock().expect("the requests");
        requests
            .iter()
            .filter(|request| request.target == target)
            .cloned()
            .collect()
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://localhost:{}{path}", self.port)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Frames {
    /// Copies of the frames do not need the window to be on screen. Screenshots show them.
    Copied,
    /// The remote layers in the native page view. The browser uses this by default.
    Remote,
}

/// In points, from the top left of the window.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2., self.y + self.height / 2.)
    }
}

/// The automation channel takes screenshots only on macOS so far.
#[cfg(target_os = "macos")]
pub struct Screenshot {
    width: usize,
    /// One row after another. Each pixel is red, green and blue, then alpha when `channels` is 4.
    pixels: Vec<u8>,
    channels: usize,
    scale_factor: f64,
}

#[cfg(target_os = "macos")]
impl Screenshot {
    /// The point is in points, from the top left of the window.
    pub fn color_at(&self, (x, y): (f64, f64)) -> [u8; 3] {
        let (x, y) = (
            (x * self.scale_factor) as usize,
            (y * self.scale_factor) as usize,
        );
        let index = (y * self.width + x) * self.channels;
        [
            self.pixels[index],
            self.pixels[index + 1],
            self.pixels[index + 2],
        ]
    }
}

/// An unpacked extension with these files, for [`Browser::start_with_extension`].
pub fn extension_directory(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a directory for the extension");
    for (name, contents) in files {
        std::fs::write(directory.path().join(name), contents).expect("the extension's file");
    }
    directory
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Welcome {
    Show,
    Skip,
}

/// Each browser has its own profile. Dropping it stops the browser.
pub struct Browser {
    child: Child,
    connection: BufReader<UnixStream>,
    next_id: u64,
    directory: tempfile::TempDir,
    _socket_directory: tempfile::TempDir,
    log: PathBuf,
}

impl Browser {
    pub fn start(urls: &[String]) -> Self {
        Self::start_with(urls, Frames::Copied)
    }

    /// Returns when every tab has loaded its page.
    pub fn start_with(urls: &[String], frames: Frames) -> Self {
        Self::start_with_ladybird_arguments(urls, frames, &[], None, Welcome::Skip, &[])
    }

    /// The browser uses the profile in the directory, which outlives it. So another browser can start with what this
    /// one left in the profile.
    pub fn start_in_profile(urls: &[String], profile: &Path) -> Self {
        Self::start_with_ladybird_arguments(
            urls,
            Frames::Copied,
            &[],
            Some(profile),
            Welcome::Skip,
            &[],
        )
    }

    /// The browser starts as for someone who has never used it, with the welcome screen.
    pub fn start_as_new_user(urls: &[String], profile: &Path) -> Self {
        Self::start_with_ladybird_arguments(
            urls,
            Frames::Copied,
            &[],
            Some(profile),
            Welcome::Show,
            &[],
        )
    }

    /// The DevTools server runs from the start, on a free port, which `state` reports as `devtools_port`.
    pub fn start_with_devtools(urls: &[String]) -> Self {
        Self::start_with_ladybird_arguments(
            urls,
            Frames::Copied,
            &["--devtools=0"],
            None,
            Welcome::Skip,
            &[],
        )
    }

    /// The notifications of pages go to the system, instead of to a list that the test clicks them in.
    #[cfg(windows)]
    pub fn start_with_system_notifications(urls: &[String]) -> Self {
        Self::start_with_ladybird_arguments(
            urls,
            Frames::Copied,
            &[],
            None,
            Welcome::Skip,
            &[("LAZYBIRD_SYSTEM_NOTIFICATIONS", "1")],
        )
    }

    /// The engine loads the unpacked extension in the directory, whose path has no spaces.
    pub fn start_with_extension(urls: &[String], extension: &Path) -> Self {
        Self::start_with_extension_and_frames(urls, extension, Frames::Copied)
    }

    pub fn start_with_extensions(urls: &[String], extensions: [&Path; 2]) -> Self {
        let [first, second] =
            extensions.map(|path| path.to_str().expect("the extension's path as UTF-8"));
        Self::start_with_ladybird_arguments(
            urls,
            Frames::Copied,
            &["--load-extension", first, "--load-extension", second],
            None,
            Welcome::Skip,
            &[],
        )
    }

    pub fn start_with_extension_and_frames(
        urls: &[String],
        extension: &Path,
        frames: Frames,
    ) -> Self {
        let extension = extension.to_str().expect("the extension's path as UTF-8");
        assert!(!extension.contains(' '), "the path {extension} has a space");
        Self::start_with_ladybird_arguments(
            urls,
            frames,
            &["--load-extension", extension],
            None,
            Welcome::Skip,
            &[],
        )
    }

    fn start_with_ladybird_arguments(
        urls: &[String],
        frames: Frames,
        ladybird_arguments: &[&str],
        profile: Option<&Path>,
        welcome: Welcome,
        environment: &[(&str, &str)],
    ) -> Self {
        let directory = tempfile::tempdir().expect("a directory for the test");
        let profile = profile.map_or_else(|| directory.path().join("profile"), Path::to_path_buf);
        let settings = profile.join("config/Settings.json");
        // The welcome screen would cover the page of a new profile.
        if welcome == Welcome::Skip && !settings.exists() {
            std::fs::create_dir_all(profile.join("config"))
                .expect("the profile's config directory");
            std::fs::write(&settings, r#"{ "firstRunComplete": true }"#)
                .expect("the profile's settings");
        }
        // On macOS, the path of a Unix socket has at most 104 bytes. The path of the temporary directory can be too
        // long. So the socket goes in `/tmp`.
        let sockets = if cfg!(windows) {
            std::env::temp_dir()
        } else {
            PathBuf::from("/tmp")
        };
        let socket_directory = tempfile::Builder::new()
            .prefix("lb")
            .tempdir_in(sockets)
            .expect("a directory for the socket");
        let socket = socket_directory.path().join("a.sock");
        let home = directory.path().join("home");
        std::fs::create_dir_all(&home).expect("a home directory");
        let log = directory.path().join("lazybird.log");
        let copy_frames = match frames {
            Frames::Copied => "1",
            Frames::Remote => "0",
        };
        let child = Command::new(env!("CARGO_BIN_EXE_lazybird"))
            .args(urls)
            .env("LAZYBIRD_AUTOMATION_SOCKET", &socket)
            .env("LAZYBIRD_PROFILE_DIR", &profile)
            .env(HOME_VARIABLE, &home)
            .env("LAZYBIRD_COPY_FRAMES", copy_frames)
            .env("LAZYBIRD_LADYBIRD_ARGS", ladybird_arguments.join(" "))
            .env("RUST_LOG", "info,lazybird=debug")
            .envs(environment.iter().copied())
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
            directory,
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
        // A click on a window that is not the key window only makes it the key window. So the window must be the key
        // window before a test clicks.
        browser.request(json!({ "op": "activate" }));
        browser
    }

    pub fn request(&mut self, request: Value) -> Value {
        let description = request.to_string();
        match self.try_request(request) {
            Ok(reply) => reply,
            Err(error) => panic!("{description} failed: {error}\n{}", self.log_tail()),
        }
    }

    pub fn try_request(&mut self, mut request: Value) -> Result<Value, String> {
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

    pub fn wait_for(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        self.wait_for_state(json!({ "op": "state" }), what, done)
    }

    /// Waits for the accessibility tree of the active tab's page, which the window holds once it asked for it.
    pub fn wait_for_accessibility(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        self.wait_for_state(json!({ "op": "accessibility" }), what, done)
    }

    /// Waits for the state of the window with the ID, which need not be the window that the user works in.
    pub fn wait_for_in(
        &mut self,
        window: &Value,
        what: &str,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        self.wait_for_state(json!({ "op": "state", "window": window }), what, done)
    }

    fn wait_for_state(
        &mut self,
        request: Value,
        what: &str,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        let started = Instant::now();
        loop {
            // Just after the browser starts, it can have no window yet. So this error does not fail the test.
            let state = match self.try_request(request.clone()) {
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

    /// Waits for something outside the browser, such as what the system reports of it.
    pub fn wait_until(&mut self, what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out waiting for {what}\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Starts a second browser with the profile of this one, as Windows does for a link from another app. The second
    /// browser gives this one the URL and ends.
    pub fn open_from_another_process(&self, url: &str, profile: &Path) {
        self.open_from_another_process_with(url, profile, &[]);
    }

    pub fn open_from_another_process_with(
        &self,
        url: &str,
        profile: &Path,
        ladybird_arguments: &[&str],
    ) {
        let mut other = Command::new(env!("CARGO_BIN_EXE_lazybird"))
            .args(["--", url])
            .env("LAZYBIRD_PROFILE_DIR", profile)
            .env(HOME_VARIABLE, self.home())
            .env("LAZYBIRD_LADYBIRD_ARGS", ladybird_arguments.join(" "))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the second browser starts");
        let started = Instant::now();
        while !matches!(other.try_wait(), Ok(Some(_))) {
            if started.elapsed() > TIMEOUT {
                other.kill().ok();
                other.wait().ok();
                panic!("the second browser didn't end\n{}", self.log_tail());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[cfg(unix)]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Runs the script in the page of the active tab. The page gives only text, which is read as JSON when it is that. So
    /// a script for a boolean ends in `String(…)`, and gives `true`, not `"true"`. Without `String` it gives null.
    pub fn eval(&mut self, script: &str) -> Value {
        self.request(json!({ "op": "eval", "script": script }))["value"].clone()
    }

    pub fn wait_for_eval(&mut self, script: &str, value: Value) {
        self.wait_for_eval_request(json!({ "op": "eval", "script": script }), value);
    }

    /// Waits for the script to give the value in the page of the tab, which can be an extension's sidebar.
    pub fn wait_for_eval_in(&mut self, tab: &Value, script: &str, value: Value) {
        self.wait_for_eval_request(json!({ "op": "eval", "script": script, "tab": tab }), value);
    }

    fn wait_for_eval_request(&mut self, request: Value, value: Value) {
        let script = request["script"].as_str().unwrap_or_default().to_owned();
        let started = Instant::now();
        loop {
            let got = self.request(request.clone())["value"].clone();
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

    /// `selector` is a CSS selector in the page of the active tab.
    pub fn click_page(&mut self, selector: &str) {
        self.request(json!({ "op": "click_page", "selector": selector }));
    }

    /// Clicks near the top left of the frame, where its first element is.
    pub fn click_in_frame(&mut self, selector: &str) {
        let frame = self.page_rect(selector);
        self.mouse("click", (frame.x + 25., frame.y + 20.), json!({}));
    }

    pub fn action(&mut self, name: &str) {
        self.request(json!({ "op": "action", "name": name }));
    }

    pub fn answer(&mut self, prompt: &str, extra: Value) {
        self.request(with(json!({ "op": "answer", "prompt": prompt }), extra));
    }

    /// The point is in points, from the top left of the window.
    pub fn mouse(&mut self, action: &str, (x, y): (f64, f64), extra: Value) {
        self.request(with(
            json!({ "op": "mouse", "action": action, "x": x, "y": y }),
            extra,
        ));
    }

    /// Holds the pointer at the position until the state is as expected. The real pointer also moves over the window,
    /// and each of its moves replaces the test's. So this sends the move again each time it looks at the state.
    pub fn hover_until(
        &mut self,
        what: &str,
        position: (f64, f64),
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        let started = Instant::now();
        loop {
            self.mouse("move", position, json!({}));
            let state = self.state();
            if done(&state) {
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

    /// `selector` is a CSS selector in the page of the active tab. This first scrolls the element to the middle of the
    /// view. The result is in points, from the top left of the window.
    pub fn page_rect(&mut self, selector: &str) -> Rect {
        let selector = serde_json::to_string(selector).expect("the selector as JSON");
        let rect = self.eval(&format!(
            "(() => {{ const e = document.querySelector({selector}); if (!e) return null; e.scrollIntoView({{block: 'center'}}); const r = e.getBoundingClientRect(); return JSON.stringify([r.left, r.top, r.width, r.height, devicePixelRatio]); }})()"
        ));
        let [x, y, width, height, ratio]: [f64; 5] = serde_json::from_value(rect.clone())
            .unwrap_or_else(|_| panic!("nothing in the page matches {selector}: {rect}"));
        let state = self.state();
        let page = &state["page"];
        let (Some(page_x), Some(page_y), Some(scale_factor)) = (
            page["x"].as_f64(),
            page["y"].as_f64(),
            state["scale_factor"].as_f64(),
        ) else {
            panic!("the page has no place in the window: {state:#}");
        };
        // The page measures in CSS pixels. One CSS pixel is `ratio` device pixels. The window measures in points. One
        // point is `scale_factor` device pixels.
        let to_points = ratio / scale_factor;
        Rect {
            x: page_x + x * to_points,
            y: page_y + y * to_points,
            width: width * to_points,
            height: height * to_points,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn screenshot(&mut self) -> Screenshot {
        let path = self.directory.path().join("screenshot.png");
        self.request(json!({ "op": "screenshot", "path": path }));
        let scale_factor = self.state()["scale_factor"]
            .as_f64()
            .expect("the window's scale factor");
        let file = std::fs::File::open(&path).expect("the screenshot");
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().expect("the screenshot is a PNG");
        let mut pixels = vec![0; reader.output_buffer_size().expect("the screenshot's size")];
        let info = reader
            .next_frame(&mut pixels)
            .expect("the screenshot's pixels");
        let channels = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            other => panic!("the screenshot's pixels are {other:?}, not RGB"),
        };
        pixels.truncate(info.buffer_size());
        Screenshot {
            width: info.width as usize,
            channels,
            pixels,
            scale_factor,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn wait_for_screenshot(
        &mut self,
        what: &str,
        done: impl Fn(&Screenshot) -> bool,
    ) -> Screenshot {
        let started = Instant::now();
        loop {
            let screenshot = self.screenshot();
            if done(&screenshot) {
                return screenshot;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out waiting for {what} in a screenshot\n{}",
                self.log_tail()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The downloads folder of the browser is in this folder.
    pub fn home(&self) -> PathBuf {
        self.directory.path().join("home")
    }

    pub fn active_tab(&mut self) -> Value {
        let state = self.state();
        let active = state["active_tab"].clone();
        state["tabs"]
            .as_array()
            .and_then(|tabs| tabs.iter().find(|tab| tab["id"] == active).cloned())
            .expect("a tab is active")
    }

    fn log_tail(&self) -> String {
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = log.lines().collect();
        let tail = lines[lines.len().saturating_sub(30)..].join("\n");
        format!("The end of the browser's log:\n{tail}")
    }
}

fn with(mut request: Value, extra: Value) -> Value {
    if let (Value::Object(request), Value::Object(extra)) = (&mut request, extra) {
        request.extend(extra);
    }
    request
}

impl Browser {
    /// Quits as the user does, and waits for the browser to end.
    pub fn quit(mut self) {
        self.action("lazybird::Quit");
        self.wait_for_end();
    }

    pub fn wait_for_end(mut self) {
        let started = Instant::now();
        while started.elapsed() < TIMEOUT {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the browser didn't quit\n{}", self.log_tail());
    }
}

/// A profile whose settings restore the windows and tabs of the last session.
pub fn profile_that_restores_sessions() -> tempfile::TempDir {
    let profile = tempfile::tempdir().expect("a directory for the profile");
    let config = profile.path().join("config");
    std::fs::create_dir_all(&config).expect("the profile's config directory");
    std::fs::write(
        config.join("Settings.json"),
        r#"{ "firstRunComplete": true, "restorePreviousSession": true }"#,
    )
    .expect("the profile's settings");
    profile
}

impl Browser {
    /// SIGTERM lets the engine stop its helper processes. `Child::kill` sends SIGKILL. So it comes only after a timeout.
    #[cfg(unix)]
    fn ask_to_end(&self) {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: This test started the process and did not reap it yet. So the PID still belongs to the browser.
        unsafe { kill(self.child.id() as i32, 15) };
    }

    /// Windows has no such signal, so this ends the helper processes too.
    #[cfg(windows)]
    fn ask_to_end(&self) {
        Command::new("taskkill")
            .args(["/T", "/F", "/PID", &self.child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok();
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.ask_to_end();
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
