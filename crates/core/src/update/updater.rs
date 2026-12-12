use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use super::digest::Sha256Digest;
use super::files::UpdateFiles;
use super::github::{LATEST_RELEASE_API, RELEASES_PAGE, ReleaseAsset, ReleaseInfo, parse_release};
use super::manifest::{
    MANIFEST_NAME, MAX_MANIFEST_BYTES, MAX_SIGNATURE_BYTES, SIGNATURE_NAME, UpdateManifest, parse_manifest,
    verify_signature,
};
use crate::config::{UpdateMode, UpdateSettings};
use crate::net::{HttpClient, HttpError, HttpRequest, ignore_progress};
use crate::version::Version;

/// 起動直後は時計の表示を優先し、少し待ってから確認する
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(60);
/// 確認するかを判定する間隔
pub const TICK_INTERVAL: Duration = Duration::from_secs(10 * 60);
pub const CHECK_INTERVAL: SignedDuration = SignedDuration::from_hours(24);
pub const RETRY_INTERVAL: SignedDuration = SignedDuration::from_hours(1);
const API_TIMEOUT: Duration = Duration::from_secs(15);
const EXE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_API_BYTES: u64 = 1024 * 1024;
const OCTET_STREAM: &str = "application/octet-stream";

/// exeを差し替えられない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallBlocked {
    DevBuild,
    NoWrite,
}

impl InstallBlocked {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::DevBuild => "開発用のビルドでは更新できません",
            Self::NoWrite => {
                "exeのあるフォルダーに書き込めないため、自動では更新できません。リリースページからダウンロードしてください"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error("リリース情報を読み取れませんでした")]
    UnreadableRelease,
    #[error("リリースに{0}がありません")]
    MissingAsset(String),
    #[error("更新ファイルの署名を確認できませんでした")]
    BadSignature,
    #[error("更新ファイルの内容がリリースと一致しません")]
    Mismatch,
    #[error("ダウンロードしたファイルが壊れています")]
    Corrupted,
    #[error("更新ファイルを書き込めませんでした: {0}")]
    Write(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateState {
    Idle,
    Checking,
    Latest,
    Available,
    Downloading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: String,
    pub progress: Option<f64>,
    pub error: Option<String>,
    pub last_checked: Option<i64>,
    pub install_blocked: Option<String>,
}

/// 署名を確かめた、ダウンロードできる新しいバージョン
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    manifest: UpdateManifest,
    exe: ReleaseAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Idle,
    Checking,
    Latest,
    Available {
        pending: Pending,
        install_error: Option<UpdateError>,
    },
    Downloading {
        pending: Pending,
    },
    Ready {
        version: Version,
    },
    Failed {
        error: UpdateError,
    },
}

pub trait UpdateEvents {
    fn status_changed(&self, status: &UpdateStatus);
    /// 利用者に知らせる
    fn notify(&self, title: &str, body: &str);
}

#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    pub product: String,
    pub current_version: Version,
    pub exe: Option<PathBuf>,
    pub keys: Vec<VerifyingKey>,
}

/// GitHubのリリースから、署名を確かめて更新する
///
/// 通信を待つ間は呼び出し元のスレッドを止めるので、専用のスレッドから呼ぶ。
#[derive(Debug)]
pub struct Updater<H, F, E> {
    config: UpdaterConfig,
    http: H,
    files: F,
    events: E,
    phase: Phase,
    release_url: String,
    last_checked: Option<Timestamp>,
    install_blocked: Option<InstallBlocked>,
    next_check_at: Option<Timestamp>,
    notified: HashSet<Version>,
}

fn asset_of<'a>(r: &'a ReleaseInfo, name: &str) -> Result<&'a ReleaseAsset, UpdateError> {
    r.assets
        .get(name)
        .ok_or_else(|| UpdateError::MissingAsset(name.to_owned()))
}

impl<H: HttpClient, F: UpdateFiles, E: UpdateEvents> Updater<H, F, E> {
    pub fn new(config: UpdaterConfig, http: H, files: F, events: E) -> Self {
        let install_blocked = config.exe.is_none().then_some(InstallBlocked::DevBuild);
        Self {
            config,
            http,
            files,
            events,
            phase: Phase::Idle,
            release_url: RELEASES_PAGE.to_owned(),
            last_checked: None,
            install_blocked,
            next_check_at: None,
            notified: HashSet::new(),
        }
    }

    #[must_use]
    pub fn status(&self) -> UpdateStatus {
        let (state, latest, progress, error) = match &self.phase {
            Phase::Idle => (UpdateState::Idle, None, None, None),
            Phase::Checking => (UpdateState::Checking, None, None, None),
            Phase::Latest => (UpdateState::Latest, None, None, None),
            Phase::Available { pending, install_error } => (
                UpdateState::Available,
                Some(pending.manifest.version),
                None,
                install_error.as_ref(),
            ),
            Phase::Downloading { pending } => (
                UpdateState::Downloading,
                Some(pending.manifest.version),
                Some(0.0),
                None,
            ),
            Phase::Ready { version } => (UpdateState::Ready, Some(*version), None, None),
            Phase::Failed { error } => (UpdateState::Error, None, None, Some(error)),
        };
        UpdateStatus {
            state,
            current_version: self.config.current_version.to_string(),
            latest_version: latest.map(|v| v.to_string()),
            release_url: self.release_url.clone(),
            progress,
            error: error.map(ToString::to_string),
            last_checked: self.last_checked.map(Timestamp::as_millisecond),
            install_blocked: self.install_blocked.map(|b| b.message().to_owned()),
        }
    }

    fn set_phase(&mut self, phase: Phase) {
        self.phase = phase;
        self.events.status_changed(&self.status());
    }

    /// 確認中・ダウンロード中・ダウンロード済みなら、新たな確認や差し替えをしない
    const fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking | Phase::Downloading { .. } | Phase::Ready { .. }
        )
    }

    fn fetch_small(&self, url: &str, max_bytes: u64, accept: &str) -> Result<Vec<u8>, HttpError> {
        let req = HttpRequest {
            url,
            max_bytes,
            accept,
            timeout: API_TIMEOUT,
        };
        self.http.get(&req, &mut ignore_progress)
    }

    fn fetch_release(&self) -> Result<ReleaseInfo, UpdateError> {
        let body = self.fetch_small(LATEST_RELEASE_API, MAX_API_BYTES, "application/vnd.github+json")?;
        parse_release(&body).ok_or(UpdateError::UnreadableRelease)
    }

    /// リリースの署名付きマニフェストを確かめ、ダウンロードするexeを決める
    fn verify_release(&self, r: &ReleaseInfo) -> Result<Pending, UpdateError> {
        let data = self.fetch_small(&asset_of(r, MANIFEST_NAME)?.url, MAX_MANIFEST_BYTES, OCTET_STREAM)?;
        let sig = self.fetch_small(&asset_of(r, SIGNATURE_NAME)?.url, MAX_SIGNATURE_BYTES, OCTET_STREAM)?;
        if !verify_signature(&data, &sig, &self.config.keys) {
            return Err(UpdateError::BadSignature);
        }
        let manifest = parse_manifest(&data, &self.config.product)
            .ok()
            .filter(|m| m.version == r.version)
            .ok_or(UpdateError::Mismatch)?;
        let exe = asset_of(r, manifest.file.as_str())?.clone();
        if exe.size != manifest.size {
            return Err(UpdateError::Mismatch);
        }
        Ok(Pending { manifest, exe })
    }

    /// 差し替えられるかを調べ直し、差し替えられるならexeのパスを返す
    fn writable_exe(&mut self) -> Option<PathBuf> {
        let exe = self.config.exe.clone();
        let blocked = match &exe {
            None => Some(InstallBlocked::DevBuild),
            Some(path) => (!self.files.can_write_beside(path)).then_some(InstallBlocked::NoWrite),
        };
        self.install_blocked = blocked;
        exe.filter(|_| blocked.is_none())
    }

    fn run_check(&mut self, now: Timestamp) {
        self.set_phase(Phase::Checking);
        let result = self.fetch_release().and_then(|r| {
            let pending = (r.version > self.config.current_version)
                .then(|| self.verify_release(&r))
                .transpose()?;
            Ok((r.page_url, pending))
        });
        self.last_checked = Some(now);
        let phase = match result {
            Ok((page_url, pending)) => {
                self.next_check_at = Some(now + CHECK_INTERVAL);
                self.release_url = page_url;
                match pending {
                    Some(pending) => {
                        let _ = self.writable_exe();
                        Phase::Available {
                            pending,
                            install_error: None,
                        }
                    }
                    None => Phase::Latest,
                }
            }
            Err(error) => {
                self.next_check_at = Some(now + RETRY_INTERVAL);
                Phase::Failed { error }
            }
        };
        self.set_phase(phase);
    }

    /// 今すぐ新しいバージョンを確認する
    pub fn check(&mut self, now: Timestamp) -> UpdateStatus {
        if !self.is_busy() {
            self.run_check(now);
        }
        self.status()
    }

    /// exeをダウンロードし、ダウンロードの進み具合を1%刻みで知らせる
    fn download(&self, pending: &Pending) -> Result<Vec<u8>, UpdateError> {
        let size = pending.manifest.size;
        let base = self.status();
        let mut last_percent = 0;
        let mut report = |received: u64| {
            let percent = u8::try_from(received.saturating_mul(100) / size).unwrap_or(100);
            if percent != last_percent {
                last_percent = percent;
                self.events.status_changed(&UpdateStatus {
                    progress: Some(f64::from(percent) / 100.0),
                    ..base.clone()
                });
            }
        };
        let req = HttpRequest {
            url: &pending.exe.url,
            max_bytes: size,
            accept: OCTET_STREAM,
            timeout: EXE_TIMEOUT,
        };
        let data = self.http.get(&req, &mut report)?;
        let intact = u64::try_from(data.len()) == Ok(size) && Sha256Digest::of(&data) == pending.manifest.sha256;
        if intact { Ok(data) } else { Err(UpdateError::Corrupted) }
    }

    /// 見つかった新しいバージョンをダウンロードし、exeの横に置く
    pub fn install(&mut self) -> UpdateStatus {
        let Phase::Available { pending, .. } = &self.phase else {
            return self.status();
        };
        let pending = pending.clone();
        let Some(exe) = self.writable_exe() else {
            self.events.status_changed(&self.status());
            return self.status();
        };
        self.set_phase(Phase::Downloading {
            pending: pending.clone(),
        });
        let manifest = &pending.manifest;
        let result = self.download(&pending).and_then(|data| {
            self.files
                .stage(&exe, &data, &manifest.sha256, &manifest.version)
                .map_err(|e| UpdateError::Write(e.to_string()))
        });
        let phase = match result {
            Ok(_) => Phase::Ready {
                version: manifest.version,
            },
            Err(e) => Phase::Available {
                pending,
                install_error: Some(e),
            },
        };
        self.set_phase(phase);
        self.status()
    }

    /// 自動の確認で見つかった新しいバージョンを、設定に従って更新するか知らせる
    fn handle_found(&mut self, settings: &UpdateSettings) {
        let Phase::Available { pending, .. } = &self.phase else {
            return;
        };
        let version = pending.manifest.version;
        if version.to_string() == settings.skip_version || !self.notified.insert(version) {
            return;
        }
        let product = self.config.product.clone();
        if settings.mode == UpdateMode::Auto && self.install_blocked.is_none() {
            let after = self.install();
            if !settings.notify {
                return;
            }
            if after.state == UpdateState::Ready {
                self.events.notify(
                    &format!("{product} v{version} に更新しました"),
                    "メニューから再起動するか、次に起動したときに新しいバージョンになります。",
                );
            } else {
                let reason = after.error.or(after.install_blocked).unwrap_or_default();
                self.events
                    .notify(&format!("{product} v{version} への自動更新に失敗しました"), &reason);
            }
        } else if settings.notify {
            self.events.notify(
                &format!("{product} v{version} があります"),
                "メニューの「更新」または設定画面の「更新」タブから更新できます。",
            );
        }
    }

    /// 定期的な確認の1回分（[`TICK_INTERVAL`]ごとに呼ぶ）
    ///
    /// `first`は起動後の最初の1回（[`FIRST_CHECK_DELAY`]の後）。前回の更新で残ったファイルを片付ける。
    pub fn tick(&mut self, first: bool, settings: &UpdateSettings, now: Timestamp) {
        if self.is_busy() {
            return;
        }
        if first && let Some(exe) = &self.config.exe {
            self.files.cleanup(exe);
        }
        if settings.mode == UpdateMode::Off || self.next_check_at.is_some_and(|t| now < t) {
            return;
        }
        self.run_check(now);
        self.handle_found(settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::github::RELEASES_PAGE;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::io;
    use std::path::Path;

    const DL: &str = "https://github.com/melpwill/DeskTick/releases/download/v1.3.0";
    const EXE: &[u8] = b"new exe";

    #[derive(Debug, Default)]
    struct FakeHttp {
        routes: HashMap<String, Result<Vec<u8>, HttpError>>,
        calls: Cell<usize>,
    }

    impl HttpClient for FakeHttp {
        fn get(&self, req: &HttpRequest<'_>, on_progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, HttpError> {
            self.calls.set(self.calls.get() + 1);
            let res = self.routes.get(req.url).cloned().unwrap_or(Err(HttpError::Status(404)));
            if let Ok(body) = &res {
                let len = u64::try_from(body.len()).unwrap();
                on_progress(len / 2);
                on_progress(len / 2);
                on_progress(len);
            }
            res
        }
    }

    #[derive(Debug, Default)]
    struct FakeFiles {
        read_only: bool,
        fail_stage: bool,
        staged: RefCell<Option<(Vec<u8>, Version)>>,
        cleaned: Cell<bool>,
    }

    impl UpdateFiles for FakeFiles {
        fn can_write_beside(&self, _: &Path) -> bool {
            !self.read_only
        }
        fn stage(&self, exe: &Path, data: &[u8], _: &Sha256Digest, version: &Version) -> io::Result<PathBuf> {
            if self.fail_stage {
                return Err(io::Error::other("disk full"));
            }
            *self.staged.borrow_mut() = Some((data.to_vec(), *version));
            Ok(exe.to_path_buf())
        }
        fn cleanup(&self, _: &Path) {
            self.cleaned.set(true);
        }
    }

    #[derive(Debug, Default)]
    struct Recorder {
        statuses: RefCell<Vec<UpdateStatus>>,
        notices: RefCell<Vec<(String, String)>>,
    }

    impl UpdateEvents for Recorder {
        fn status_changed(&self, status: &UpdateStatus) {
            self.statuses.borrow_mut().push(status.clone());
        }
        fn notify(&self, title: &str, body: &str) {
            self.notices.borrow_mut().push((title.into(), body.into()));
        }
    }

    type TestUpdater = Updater<FakeHttp, FakeFiles, Recorder>;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn manifest(version: &str, size: usize) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "product": "DeskTick",
            "version": version,
            "file": "DeskTick.exe",
            "size": size,
            "sha256": Sha256Digest::of(EXE).to_string(),
        }))
        .unwrap()
    }

    /// v1.3.0のリリースと、その添付ファイルを返すHTTP
    fn http_with(manifest_body: Vec<u8>, exe_size: usize) -> FakeHttp {
        let release = json!({
            "draft": false,
            "prerelease": false,
            "tag_name": "v1.3.0",
            "html_url": format!("{RELEASES_PAGE}/tag/v1.3.0"),
            "assets": [
                { "name": "DeskTick.exe", "size": exe_size, "browser_download_url": format!("{DL}/DeskTick.exe") },
                { "name": MANIFEST_NAME, "size": 1, "browser_download_url": format!("{DL}/{MANIFEST_NAME}") },
                { "name": SIGNATURE_NAME, "size": 1, "browser_download_url": format!("{DL}/{SIGNATURE_NAME}") },
            ],
        });
        let sig = STANDARD.encode(key().sign(&manifest_body).to_bytes()).into_bytes();
        let routes = [
            (LATEST_RELEASE_API.to_owned(), Ok(serde_json::to_vec(&release).unwrap())),
            (format!("{DL}/{MANIFEST_NAME}"), Ok(manifest_body)),
            (format!("{DL}/{SIGNATURE_NAME}"), Ok(sig)),
            (format!("{DL}/DeskTick.exe"), Ok(EXE.to_vec())),
        ];
        FakeHttp {
            routes: routes.into_iter().collect(),
            calls: Cell::new(0),
        }
    }

    fn valid_http() -> FakeHttp {
        http_with(manifest("1.3.0", EXE.len()), EXE.len())
    }

    fn updater_with(http: FakeHttp, files: FakeFiles, exe: Option<&str>) -> TestUpdater {
        let config = UpdaterConfig {
            product: "DeskTick".into(),
            current_version: "1.2.6".parse().unwrap(),
            exe: exe.map(PathBuf::from),
            keys: vec![key().verifying_key()],
        };
        Updater::new(config, http, files, Recorder::default())
    }

    fn updater(http: FakeHttp) -> TestUpdater {
        updater_with(http, FakeFiles::default(), Some("C:/app/DeskTick.exe"))
    }

    fn settings(mode: UpdateMode, notify: bool) -> UpdateSettings {
        UpdateSettings {
            mode,
            notify,
            skip_version: String::new(),
        }
    }

    fn now() -> Timestamp {
        "2026-12-13T00:00:00Z".parse().unwrap()
    }

    #[test]
    fn 新しいバージョンを署名を確かめてから知らせる() {
        let mut u = updater(valid_http());
        let s = u.check(now());
        assert_eq!(s.state, UpdateState::Available);
        assert_eq!(s.latest_version.as_deref(), Some("1.3.0"));
        assert_eq!(s.release_url, format!("{RELEASES_PAGE}/tag/v1.3.0"));
        assert_eq!(s.last_checked, Some(now().as_millisecond()));
        assert_eq!(s.install_blocked, None);
        let states: Vec<UpdateState> = u.events.statuses.borrow().iter().map(|s| s.state).collect();
        assert_eq!(states, [UpdateState::Checking, UpdateState::Available]);
    }

    #[test]
    fn 同じか古いバージョンなら最新と知らせる() {
        let mut u = updater(valid_http());
        u.config.current_version = "1.3.0".parse().unwrap();
        assert_eq!(u.check(now()).state, UpdateState::Latest);
        assert_eq!(u.status().latest_version, None);
    }

    #[test]
    fn 確かめられないリリースはエラーにする() {
        let cases: [(FakeHttp, UpdateError); 5] = [
            (FakeHttp::default(), UpdateError::Http(HttpError::Status(404))),
            (
                http_with(manifest("1.3.0", 7), 7).with(LATEST_RELEASE_API, b"{}"),
                UpdateError::UnreadableRelease,
            ),
            (
                http_with(manifest("1.3.0", 7), 7).with(&format!("{DL}/{SIGNATURE_NAME}"), b"AAAA"),
                UpdateError::BadSignature,
            ),
            (http_with(manifest("1.2.9", 7), 7), UpdateError::Mismatch),
            (http_with(manifest("1.3.0", 7), 8), UpdateError::Mismatch),
        ];
        for (http, expected) in cases {
            let mut u = updater(http);
            let s = u.check(now());
            assert_eq!(s.state, UpdateState::Error);
            assert_eq!(s.error, Some(expected.to_string()));
        }
    }

    #[test]
    fn 添付ファイルがなければエラーにする() {
        let mut http = valid_http();
        let release = json!({ "draft": false, "prerelease": false, "tag_name": "v1.3.0", "assets": [] });
        http.routes
            .insert(LATEST_RELEASE_API.into(), Ok(serde_json::to_vec(&release).unwrap()));
        let mut u = updater(http);
        assert_eq!(
            u.check(now()).error,
            Some(format!("リリースに{MANIFEST_NAME}がありません"))
        );
    }

    #[test]
    fn 署名やexeが添付されていない_取得できなければエラーにする() {
        let without = |name: &str| {
            let mut http = valid_http();
            let release: serde_json::Value =
                serde_json::from_slice(http.routes[LATEST_RELEASE_API].as_ref().unwrap()).unwrap();
            let assets: Vec<_> = release["assets"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|a| a["name"] != name)
                .cloned()
                .collect();
            let mut release = release;
            release["assets"] = json!(assets);
            http.routes
                .insert(LATEST_RELEASE_API.into(), Ok(serde_json::to_vec(&release).unwrap()));
            http
        };
        for name in [SIGNATURE_NAME, "DeskTick.exe"] {
            let mut u = updater(without(name));
            assert_eq!(u.check(now()).error, Some(format!("リリースに{name}がありません")));
        }
        for name in [MANIFEST_NAME, SIGNATURE_NAME] {
            let mut http = valid_http();
            http.routes.remove(&format!("{DL}/{name}"));
            let mut u = updater(http);
            assert_eq!(u.check(now()).error, Some(HttpError::Status(404).to_string()));
        }
    }

    #[test]
    fn ダウンロードして横に置き_進み具合を知らせる() {
        let mut u = updater(valid_http());
        u.check(now());
        let s = u.install();
        assert_eq!(s.state, UpdateState::Ready);
        assert_eq!(s.latest_version.as_deref(), Some("1.3.0"));
        assert_eq!(
            u.files.staged.borrow().clone(),
            Some((EXE.to_vec(), "1.3.0".parse().unwrap()))
        );
        let progress: Vec<Option<f64>> = u
            .events
            .statuses
            .borrow()
            .iter()
            .filter(|s| s.state == UpdateState::Downloading)
            .map(|s| s.progress)
            .collect();
        assert_eq!(progress, [Some(0.0), Some(0.42), Some(1.0)]);
        assert_eq!(
            u.check(now()).state,
            UpdateState::Ready,
            "ダウンロード済みなら確認しない"
        );
    }

    #[test]
    fn 壊れたダウンロードや書き込みの失敗はやり直せる状態に戻す() {
        let mut http = valid_http();
        http.routes
            .insert(format!("{DL}/DeskTick.exe"), Ok(b"evil ex".to_vec()));
        let mut u = updater(http);
        u.check(now());
        let s = u.install();
        assert_eq!(s.state, UpdateState::Available);
        assert_eq!(s.error, Some(UpdateError::Corrupted.to_string()));

        let files = FakeFiles {
            fail_stage: true,
            ..FakeFiles::default()
        };
        let mut u = updater_with(valid_http(), files, Some("C:/app/DeskTick.exe"));
        u.check(now());
        assert_eq!(
            u.install().error,
            Some("更新ファイルを書き込めませんでした: disk full".into())
        );
    }

    #[test]
    fn 差し替えられない環境ではダウンロードしない() {
        let mut dev = updater_with(valid_http(), FakeFiles::default(), None);
        assert_eq!(
            dev.status().install_blocked.as_deref(),
            Some(InstallBlocked::DevBuild.message())
        );
        dev.check(now());
        assert_eq!(dev.install().state, UpdateState::Available);

        let files = FakeFiles {
            read_only: true,
            ..FakeFiles::default()
        };
        let mut read_only = updater_with(valid_http(), files, Some("C:/app/DeskTick.exe"));
        read_only.check(now());
        let s = read_only.install();
        assert_eq!(s.state, UpdateState::Available);
        assert_eq!(s.install_blocked.as_deref(), Some(InstallBlocked::NoWrite.message()));
    }

    #[test]
    fn 見つかっていなければダウンロードしない() {
        let mut u = updater(valid_http());
        assert_eq!(u.install().state, UpdateState::Idle);
    }

    #[test]
    fn 自動更新の設定なら更新して知らせる() {
        let mut u = updater(valid_http());
        u.tick(true, &settings(UpdateMode::Auto, true), now());
        assert!(u.files.cleaned.get());
        assert_eq!(u.status().state, UpdateState::Ready);
        assert_eq!(u.events.notices.borrow()[0].0, "DeskTick v1.3.0 に更新しました");
    }

    #[test]
    fn 自動更新に失敗したら理由を知らせる() {
        let mut http = valid_http();
        http.routes
            .insert(format!("{DL}/DeskTick.exe"), Err(HttpError::Timeout));
        let mut u = updater(http);
        u.tick(false, &settings(UpdateMode::Auto, true), now());
        assert_eq!(
            u.events.notices.borrow()[0],
            (
                "DeskTick v1.3.0 への自動更新に失敗しました".to_owned(),
                HttpError::Timeout.to_string()
            )
        );
        assert!(!u.files.cleaned.get());
    }

    #[test]
    fn 自動更新でも知らせない設定なら知らせない() {
        let mut u = updater(valid_http());
        u.tick(false, &settings(UpdateMode::Auto, false), now());
        assert_eq!(u.status().state, UpdateState::Ready);
        assert!(u.events.notices.borrow().is_empty());
    }

    #[test]
    fn 確認だけの設定なら一度だけ知らせ_見送ったバージョンは知らせない() {
        let mut u = updater(valid_http());
        let notify = settings(UpdateMode::Notify, true);
        u.tick(false, &notify, now());
        assert_eq!(u.status().state, UpdateState::Available);
        assert_eq!(u.events.notices.borrow()[0].0, "DeskTick v1.3.0 があります");
        u.tick(false, &notify, now() + CHECK_INTERVAL);
        assert_eq!(u.events.notices.borrow().len(), 1);

        let mut skipped = updater(valid_http());
        let skip = UpdateSettings {
            skip_version: "1.3.0".into(),
            ..notify
        };
        skipped.tick(false, &skip, now());
        let mut silent = updater(valid_http());
        silent.tick(false, &settings(UpdateMode::Notify, false), now());
        assert!(skipped.events.notices.borrow().is_empty());
        assert!(silent.events.notices.borrow().is_empty());
    }

    #[test]
    fn 確認の間隔を空け_失敗したら早めにやり直す() {
        let mut u = updater(valid_http());
        u.config.current_version = "1.3.0".parse().unwrap();
        let notify = settings(UpdateMode::Notify, true);
        u.tick(false, &notify, now());
        u.tick(false, &notify, now() + CHECK_INTERVAL - SignedDuration::from_secs(1));
        assert_eq!(u.http.calls.get(), 1);
        u.tick(false, &notify, now() + CHECK_INTERVAL);
        assert_eq!(u.http.calls.get(), 2);

        let mut failing = updater(FakeHttp::default());
        failing.tick(false, &notify, now());
        failing.tick(false, &notify, now() + RETRY_INTERVAL);
        assert_eq!(failing.http.calls.get(), 2);
    }

    #[test]
    fn 確認しない設定やダウンロード済みなら確認しない() {
        let mut off = updater(valid_http());
        off.tick(true, &settings(UpdateMode::Off, true), now());
        assert_eq!(off.http.calls.get(), 0);
        assert!(off.files.cleaned.get());

        let mut ready = updater(valid_http());
        ready.tick(false, &settings(UpdateMode::Auto, false), now());
        let calls = ready.http.calls.get();
        ready.tick(true, &settings(UpdateMode::Auto, false), now() + CHECK_INTERVAL);
        assert_eq!(ready.http.calls.get(), calls);
        assert!(!ready.files.cleaned.get());
    }

    impl FakeHttp {
        fn with(mut self, url: &str, body: &[u8]) -> Self {
            self.routes.insert(url.to_owned(), Ok(body.to_vec()));
            self
        }
    }
}
