use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::digest::Sha256Digest;
use crate::version::Version;

pub const NEW_SUFFIX: &str = ".new";
pub const OLD_SUFFIX: &str = ".old";
pub const STAGED_SUFFIX: &str = ".new.json";
const PROBE_SUFFIX: &str = ".write-test";

pub trait UpdateFiles {
    /// exeと同じフォルダーにファイルを作れるか
    fn can_write_beside(&self, exe: &Path) -> bool;

    /// 新しいexeを"<exe>.new"として書き、読み直して確かめてから、バージョンとSHA-256を記録する
    ///
    /// # Errors
    ///
    /// 書き込みに失敗するか、読み直した内容が一致しなければエラーを返す
    fn stage(&self, exe: &Path, data: &[u8], sha256: &Sha256Digest, version: &Version) -> io::Result<PathBuf>;

    fn cleanup(&self, exe: &Path);
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FsUpdateFiles;

#[derive(Deserialize)]
struct StagedRecord {
    version: String,
    sha256: String,
}

#[must_use]
pub fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(suffix);
    p.into()
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl UpdateFiles for FsUpdateFiles {
    fn can_write_beside(&self, exe: &Path) -> bool {
        let probe = with_suffix(exe, PROBE_SUFFIX);
        fs::write(&probe, b"").and_then(|()| fs::remove_file(&probe)).is_ok()
    }

    fn stage(&self, exe: &Path, data: &[u8], sha256: &Sha256Digest, version: &Version) -> io::Result<PathBuf> {
        let staged = with_suffix(exe, NEW_SUFFIX);
        let record = with_suffix(exe, STAGED_SUFFIX);
        let content = serde_json::json!({ "version": version.to_string(), "sha256": sha256.to_string() }).to_string();
        remove_if_exists(&record)
            .and_then(|()| remove_if_exists(&staged))
            .and_then(|()| fs::write(&staged, data))
            .and_then(|()| fs::read(&staged))
            .and_then(|written| {
                if Sha256Digest::of(&written) == *sha256 {
                    Ok(())
                } else {
                    let _ = fs::remove_file(&staged);
                    Err(io::Error::other("書き込んだファイルの内容が一致しません"))
                }
            })
            .and_then(|()| fs::write(&record, content))
            .map(|()| staged)
    }

    fn cleanup(&self, exe: &Path) {
        for suffix in [NEW_SUFFIX, OLD_SUFFIX, STAGED_SUFFIX, PROBE_SUFFIX] {
            let _ = remove_if_exists(&with_suffix(exe, suffix));
        }
    }
}

/// 前回差し替えられなかった"<exe>.new"を、起動時に差し替えてよいか
///
/// 記録は読んだら消す。記録があり、今より新しく、"<exe>.new"の内容が記録と一致すればtrue
#[must_use]
pub fn take_staged(exe: &Path, current: &Version) -> bool {
    let record = with_suffix(exe, STAGED_SUFFIX);
    fs::read_to_string(&record)
        .ok()
        .inspect(|_| {
            let _ = fs::remove_file(&record);
        })
        .and_then(|text| serde_json::from_str::<StagedRecord>(&text).ok())
        .filter(|r| r.version.parse::<Version>().is_ok_and(|v| v > *current))
        .and_then(|r| r.sha256.parse::<Sha256Digest>().ok())
        .is_some_and(|sha| fs::read(with_suffix(exe, NEW_SUFFIX)).is_ok_and(|d| Sha256Digest::of(&d) == sha))
}

/// exeを"<exe>.old"に退避し、"<exe>.new"を元の名前にする
///
/// Windowsでは実行中のexeでもリネームできるので、アプリを動かしたまま差し替えられる
///
/// # Errors
///
/// 退避や差し替えに失敗するとエラーを返す
pub fn swap_in(exe: &Path) -> io::Result<()> {
    let old = with_suffix(exe, OLD_SUFFIX);
    remove_if_exists(&old)?;
    fs::rename(exe, &old)?;
    fs::rename(with_suffix(exe, NEW_SUFFIX), exe).inspect_err(|_| {
        let _ = fs::rename(&old, exe);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("DeskTick.exe");
        fs::write(&exe, b"old").unwrap();
        (dir, exe)
    }

    #[test]
    fn exeの横に書き込めるかを確かめる() {
        let (dir, exe) = setup();
        assert!(FsUpdateFiles.can_write_beside(&exe));
        assert!(!with_suffix(&exe, PROBE_SUFFIX).exists());
        assert!(!FsUpdateFiles.can_write_beside(&dir.path().join("missing").join("DeskTick.exe")));
    }

    #[test]
    fn 新しいexeと記録を置き_起動時に差し替えてよいか確かめる() {
        let (_dir, exe) = setup();
        let staged = FsUpdateFiles
            .stage(&exe, b"new", &Sha256Digest::of(b"new"), &v("1.2.4"))
            .unwrap();
        assert_eq!(fs::read(&staged).unwrap(), b"new");
        assert!(take_staged(&exe, &v("1.2.3")));
        assert!(!with_suffix(&exe, STAGED_SUFFIX).exists(), "記録は読んだら消す");
        assert!(!take_staged(&exe, &v("1.2.3")), "記録がなければ差し替えない");
    }

    #[test]
    fn 古い_壊れた_一致しない記録では差し替えない() {
        let (_dir, exe) = setup();
        let stage = |version: &str| {
            FsUpdateFiles
                .stage(&exe, b"new", &Sha256Digest::of(b"new"), &v(version))
                .unwrap();
        };
        stage("1.2.3");
        assert!(!take_staged(&exe, &v("1.2.3")));
        stage("1.2.4");
        fs::write(with_suffix(&exe, NEW_SUFFIX), b"tampered").unwrap();
        assert!(!take_staged(&exe, &v("1.2.3")));
        for record in ["{", r#"{"version":"1.2.4","sha256":"bad"}"#] {
            fs::write(with_suffix(&exe, STAGED_SUFFIX), record).unwrap();
            assert!(!take_staged(&exe, &v("1.2.3")), "{record}");
        }
    }

    #[test]
    fn 書き込んだ内容が一致しなければ置かない() {
        let (dir, exe) = setup();
        let err = FsUpdateFiles
            .stage(&exe, b"new", &Sha256Digest::of(b"other"), &v("1.2.4"))
            .unwrap_err();
        assert_eq!(err.to_string(), "書き込んだファイルの内容が一致しません");
        assert!(!with_suffix(&exe, NEW_SUFFIX).exists());
        let missing = dir.path().join("missing").join("DeskTick.exe");
        assert!(
            FsUpdateFiles
                .stage(&missing, b"new", &Sha256Digest::of(b"new"), &v("1.2.4"))
                .is_err()
        );
    }

    #[test]
    fn exeを退避して新しいexeに差し替え_残ったファイルを片付ける() {
        let (_dir, exe) = setup();
        fs::write(with_suffix(&exe, OLD_SUFFIX), b"older").unwrap();
        fs::write(with_suffix(&exe, NEW_SUFFIX), b"new").unwrap();
        swap_in(&exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(with_suffix(&exe, OLD_SUFFIX)).unwrap(), b"old");
        FsUpdateFiles.cleanup(&exe);
        assert!(!with_suffix(&exe, OLD_SUFFIX).exists());
        assert!(exe.exists());
    }

    #[test]
    fn 差し替えに失敗したら元に戻す() {
        let (dir, exe) = setup();
        assert!(swap_in(&exe).is_err(), "新しいexeがない");
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert!(swap_in(&dir.path().join("missing.exe")).is_err(), "exeがない");
        fs::create_dir(with_suffix(&exe, OLD_SUFFIX)).unwrap();
        assert!(swap_in(&exe).is_err(), "退避先を消せない");
        assert_eq!(fs::read(&exe).unwrap(), b"old");
    }
}
