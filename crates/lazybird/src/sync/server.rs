//! The requests to a Lazybird Sync server. Its API is in the `lazybird-sync` repository, in `src/api.rs`.

use std::{fmt, time::Duration};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

/// The server takes and gives this many records at a time.
pub const MAX_RECORDS: usize = 1000;
const MAX_ANSWER_SIZE: u64 = 256 * 1024 * 1024;

pub const HISTORY: &str = "history";
pub const BOOKMARKS: &str = "bookmarks";
pub const TABS: &str = "tabs";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub collection: String,
    pub id: String,
    /// `None` deletes the record.
    pub data: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Changes {
    pub records: Vec<Record>,
    pub cursor: i64,
    pub latest: i64,
    pub history_retention_days: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerError {
    /// The account does not exist: the sync key changed, or the code is for another server.
    NoAccount,
    SignupsClosed,
    /// Another machine pushed since the last pull.
    Conflict,
    /// No answer came from the server, or a proxy in front of it says so.
    Unreachable(String),
    Failed(String),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::NoAccount => "The server doesn't know this sync key.",
            Self::SignupsClosed => {
                "This server accepts no new accounts. Paste the sync key of a device that is connected."
            }
            Self::Conflict => "Other devices are syncing now. Lazybird tries again soon.",
            Self::Unreachable(message) | Self::Failed(message) => message,
        })
    }
}

/// Where the account is: the server's URL and the token.
#[derive(Clone)]
pub struct Account {
    pub server: String,
    pub token: String,
}

/// Tests use a server of their own.
pub trait SyncServer: Send + Sync {
    /// Does nothing if the account exists.
    fn create(&self, account: &Account) -> Result<(), ServerError>;
    fn delete(&self, account: &Account) -> Result<(), ServerError>;
    fn pull(&self, account: &Account, since: i64) -> Result<Changes, ServerError>;
    /// Returns the new cursor. `cursor` must be the one of the latest change.
    fn push(&self, account: &Account, cursor: i64, records: &[Record]) -> Result<i64, ServerError>;
}

pub struct HttpServer {
    agent: ureq::Agent,
}

impl HttpServer {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .user_agent("Lazybird")
            .http_status_as_error(false)
            // The token must not go to another server.
            .max_redirects(0)
            .build()
            .into();
        Self { agent }
    }

    fn send(
        &self,
        method: &str,
        account: &Account,
        path: &str,
        body: String,
    ) -> Result<String, ServerError> {
        let failed = |message: String| ServerError::Failed(message);
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", account.server))
            .header("Authorization", format!("Bearer {}", account.token))
            .header("Content-Type", "application/json")
            .body(body)
            .map_err(|_| failed("This is not the URL of a server.".into()))?;
        let mut response = self.agent.run(request).map_err(|error| {
            ServerError::Unreachable(format!("Unable to reach the server: {error}"))
        })?;
        match response.status().as_u16() {
            200..=299 => response
                .body_mut()
                .with_config()
                .limit(MAX_ANSWER_SIZE)
                .read_to_string()
                .map_err(|error| failed(format!("Unable to read the server's answer: {error}"))),
            401 => Err(ServerError::NoAccount),
            403 => Err(ServerError::SignupsClosed),
            409 => Err(ServerError::Conflict),
            // The server refuses records of a kind that it does not know.
            422 => Err(failed(
                "The server is too old for this Lazybird. Update Lazybird Sync on the server."
                    .into(),
            )),
            404 => Err(failed("There is no Lazybird Sync at this URL.".into())),
            status @ 502..=504 => Err(ServerError::Unreachable(format!(
                "Unable to reach the server: its proxy answered with the error {status}."
            ))),
            status => Err(failed(format!(
                "The server answered with the error {status}."
            ))),
        }
    }
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, ServerError> {
    serde_json::from_str(text)
        .map_err(|_| ServerError::Failed("There is no Lazybird Sync at this URL.".into()))
}

impl SyncServer for HttpServer {
    fn create(&self, account: &Account) -> Result<(), ServerError> {
        self.send("PUT", account, "/v1/account", String::new())?;
        // Another kind of server can also answer the request above without an error.
        self.pull(account, 0).map(drop)
    }

    fn delete(&self, account: &Account) -> Result<(), ServerError> {
        self.send("DELETE", account, "/v1/account", String::new())
            .map(drop)
    }

    fn pull(&self, account: &Account, since: i64) -> Result<Changes, ServerError> {
        let path = format!("/v1/changes?since={since}");
        parse(&self.send("GET", account, &path, String::new())?)
    }

    fn push(&self, account: &Account, cursor: i64, records: &[Record]) -> Result<i64, ServerError> {
        #[derive(Deserialize)]
        struct Pushed {
            cursor: i64,
        }
        let body = json!({ "cursor": cursor, "records": records }).to_string();
        let pushed: Pushed = parse(&self.send("POST", account, "/v1/changes", body)?)?;
        Ok(pushed.cursor)
    }
}

#[cfg(test)]
pub mod test_support {
    use std::collections::HashMap;

    use parking_lot::Mutex;

    use super::*;

    #[derive(Default)]
    struct Stored {
        cursor: i64,
        records: Vec<(i64, Record)>,
    }

    /// Keeps the accounts in memory, by their tokens.
    #[derive(Default)]
    pub struct FakeServer {
        accounts: Mutex<HashMap<String, Stored>>,
        pub signups_closed: Mutex<bool>,
        pub offline: Mutex<bool>,
    }

    impl FakeServer {
        pub fn account_count(&self) -> usize {
            self.accounts.lock().len()
        }

        fn with<T>(
            &self,
            account: &Account,
            f: impl FnOnce(&mut Stored) -> Result<T, ServerError>,
        ) -> Result<T, ServerError> {
            if *self.offline.lock() {
                return Err(ServerError::Unreachable("offline".into()));
            }
            f(self
                .accounts
                .lock()
                .get_mut(&account.token)
                .ok_or(ServerError::NoAccount)?)
        }
    }

    impl SyncServer for FakeServer {
        fn create(&self, account: &Account) -> Result<(), ServerError> {
            let mut accounts = self.accounts.lock();
            if *self.signups_closed.lock() {
                return Err(ServerError::SignupsClosed);
            }
            accounts.entry(account.token.clone()).or_default();
            Ok(())
        }

        fn delete(&self, account: &Account) -> Result<(), ServerError> {
            self.with(account, |_| Ok(()))?;
            self.accounts.lock().remove(&account.token);
            Ok(())
        }

        fn pull(&self, account: &Account, since: i64) -> Result<Changes, ServerError> {
            self.with(account, |stored| {
                let records: Vec<_> = stored
                    .records
                    .iter()
                    .filter(|(seq, _)| *seq > since)
                    .take(MAX_RECORDS)
                    .cloned()
                    .collect();
                let cursor = match records.last() {
                    Some((seq, _)) if records.len() == MAX_RECORDS => *seq,
                    _ => stored.cursor,
                };
                Ok(Changes {
                    records: records.into_iter().map(|(_, record)| record).collect(),
                    cursor,
                    latest: stored.cursor,
                    history_retention_days: 1825,
                })
            })
        }

        fn push(
            &self,
            account: &Account,
            cursor: i64,
            records: &[Record],
        ) -> Result<i64, ServerError> {
            self.with(account, |stored| {
                if stored.cursor != cursor {
                    return Err(ServerError::Conflict);
                }
                for record in records {
                    stored.cursor += 1;
                    stored.records.retain(|(_, other)| {
                        (&other.collection, &other.id) != (&record.collection, &record.id)
                    });
                    if record.data.is_some() {
                        stored.records.push((stored.cursor, record.clone()));
                    }
                }
                Ok(stored.cursor)
            })
        }
    }
}
