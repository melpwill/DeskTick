use std::fmt::Display;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};

use desktick_core::alerts::AlertPause;
use desktick_core::config::ConfigStore;
use desktick_core::ntp::NtpSync;
use desktick_core::update::UpdateStatus;

use crate::paths::Paths;
use crate::update::UpdateCommand;

/// スレッドの間で共有する状態
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) paths: Paths,
    pub(crate) store: Mutex<ConfigStore>,
    pub(crate) ntp: Mutex<NtpSync>,
    pub(crate) update: Mutex<Option<UpdateStatus>>,
    pub(crate) pause: Mutex<AlertPause>,
    pub(crate) placed: AtomicBool,
    pub(crate) relaunch: AtomicBool,
    pub(crate) ntp_tx: Sender<()>,
    pub(crate) update_tx: Sender<UpdateCommand>,
}

impl Shared {
    pub(crate) fn new(paths: Paths, ntp_tx: Sender<()>, update_tx: Sender<UpdateCommand>) -> Self {
        Self {
            store: Mutex::new(ConfigStore::open(paths.config.clone())),
            paths,
            ntp: Mutex::new(NtpSync::default()),
            update: Mutex::new(None),
            pause: Mutex::new(AlertPause::default()),
            placed: AtomicBool::new(false),
            relaunch: AtomicBool::new(false),
            ntp_tx,
            update_tx,
        }
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn report(context: &str, e: impl Display) {
    eprintln!("{context}: {e}");
}
