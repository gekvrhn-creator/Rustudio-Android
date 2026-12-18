//! Independent Rokori identity state for the Studio account panel.
//!
//! This deliberately does not share the Roblox account/client state. It can
//! restore and disconnect a validated Rokori session; credential acquisition
//! is left to a separately verified sign-in handoff.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use rustudio_account::{rokori, Profile};

enum Message {
    Restored(Result<Option<rokori::Session>, String>),
    Disconnected(Result<(), String>),
}

/// UI-safe status. Session secrets never leave the account crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Checking,
    Connected(Profile),
    Disconnected(Option<String>),
}

/// Rokori account lifecycle, independent from the existing Roblox Account.
pub struct RokoriAccount {
    status: Status,
    session: Option<rokori::Session>,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    restored: bool,
    busy: bool,
}

impl Default for RokoriAccount {
    fn default() -> Self {
        Self::new()
    }
}

impl RokoriAccount {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            status: Status::Checking,
            session: None,
            tx,
            rx,
            restored: false,
            busy: false,
        }
    }

    /// Starts one background restore; network access never blocks the UI.
    pub fn restore(&mut self) {
        if self.restored || self.busy {
            return;
        }
        self.restored = true;
        self.busy = true;
        self.status = Status::Checking;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = rokori::restore().map_err(|e| e.to_string());
            let _ = tx.send(Message::Restored(result));
        });
    }

    /// Drain completed background work on the editor thread.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        loop {
            match self.rx.try_recv() {
                Ok(Message::Restored(result)) => {
                    self.busy = false;
                    match result {
                        Ok(Some(session)) => {
                            self.status = Status::Connected(session.profile.clone());
                            self.session = Some(session);
                        }
                        Ok(None) => {
                            self.status = Status::Disconnected(None);
                            self.session = None;
                        }
                        Err(error) => {
                            self.status = Status::Disconnected(Some(error));
                            self.session = None;
                        }
                    }
                    changed = true;
                }
                Ok(Message::Disconnected(result)) => {
                    self.busy = false;
                    match result {
                        Ok(()) => {
                            self.session = None;
                            self.status = Status::Disconnected(None);
                        }
                        Err(error) => {
                            self.status = Status::Disconnected(Some(error));
                        }
                    }
                    changed = true;
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        changed
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn status_label(&self) -> String {
        match &self.status {
            Status::Checking => "Checking Rokori session…".to_string(),
            Status::Connected(profile) => profile.display(),
            Status::Disconnected(Some(error)) => format!("Not connected: {error}"),
            Status::Disconnected(None) => "Not connected".to_string(),
        }
    }

    pub fn connected(&self) -> bool {
        matches!(&self.status, Status::Connected(_))
    }

    /// Clear the independent Rokori keyring entry without touching Roblox.
    pub fn disconnect(&mut self) {
        if self.busy || self.session.is_none() {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = rokori::disconnect().map_err(|e| e.to_string());
            let _ = tx.send(Message::Disconnected(result));
        });
    }
}
