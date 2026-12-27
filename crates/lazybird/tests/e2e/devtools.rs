use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};

use serde_json::{Value, json};

use crate::support::{Browser, Pages, TIMEOUT};

const PAGE: &str = "<!doctype html><title>inspected</title>";

/// A client of the DevTools protocol, in which a packet is its length, a colon and JSON.
struct DevToolsClient(BufReader<TcpStream>);

impl DevToolsClient {
    /// Returns when the server has greeted the client.
    fn connect(port: u16) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("the DevTools server");
        stream.set_read_timeout(Some(TIMEOUT)).expect("a timeout");
        let mut client = Self(BufReader::new(stream));
        assert_eq!(client.read()["applicationType"], "browser");
        client
    }

    fn request(&mut self, packet: &Value) -> Value {
        let packet = packet.to_string();
        write!(self.0.get_mut(), "{}:{packet}", packet.len()).expect("the request is sent");
        self.read()
    }

    fn read(&mut self) -> Value {
        let mut length = Vec::new();
        self.0.read_until(b':', &mut length).expect("a length");
        let length = String::from_utf8_lossy(&length);
        let length = length.trim_end_matches(':').parse().expect("a length");
        let mut packet = vec![0; length];
        self.0.read_exact(&mut packet).expect("a packet");
        serde_json::from_slice(&packet).expect("a packet in JSON")
    }
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn the_devtools_server_stops_when_its_client_disconnects() {
    let pages = Pages::serve(&[("/", PAGE)]);
    let mut browser = Browser::start_with_devtools(&[pages.url("/")]);
    let state = browser.wait_for("the DevTools server", |state| {
        state["devtools_port"].is_u64()
    });
    let port = state["devtools_port"]
        .as_u64()
        .and_then(|port| u16::try_from(port).ok())
        .expect("a port");

    let mut client = DevToolsClient::connect(port);
    let tabs = client.request(&json!({ "to": "root", "type": "listTabs" }));
    assert_eq!(tabs["tabs"][0]["title"], "inspected", "{tabs}");
    assert_eq!(browser.state()["devtools_port"], port);

    drop(client);
    browser.wait_for("the DevTools server to stop", |state| {
        state["devtools_port"].is_null()
    });
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect_err("nothing listens on the port");
}
