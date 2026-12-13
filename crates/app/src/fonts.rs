use std::sync::OnceLock;

use fontdb::{Database, Language};

static FONTS: OnceLock<Vec<String>> = OnceLock::new();

fn family_name(families: &[(String, Language)]) -> Option<&str> {
    families
        .iter()
        .find(|(_, lang)| *lang == Language::Japanese_Japan)
        .or_else(|| families.first())
        .map(|(name, _)| name.as_str())
}

fn load() -> Vec<String> {
    let mut db = Database::new();
    db.load_system_fonts();
    let mut names: Vec<String> = db
        .faces()
        .filter_map(|face| family_name(&face.families))
        .map(str::to_owned)
        .collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.dedup();
    names
}

/// インストール済みのフォントの名前。初回だけフォントのファイルを読み、以降は使い回す
pub(crate) fn list() -> Vec<String> {
    FONTS.get_or_init(load).clone()
}
