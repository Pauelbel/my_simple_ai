use crate::models_host::{b64, hex_digest, http_client, label_ok, parse_version, read_response};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
};
use tauri::{
    http::{Method, Request, Response},
    AppHandle, Manager, State,
};

const MAX_CATALOG_ENTRIES: usize = 64;
const BUNDLED_CATALOG: &[u8] = include_bytes!("../../../plugins/catalog-desktop.signed.json");
const BUNDLED_CHAT: &[u8] = include_bytes!("../../../plugins/chat/package.json");
const MIN_CHAT_VERSION: [u16; 3] = [1, 3, 0];

fn bundled(id: &str) -> Option<&'static [u8]> {
    match id {
        "chat" => Some(BUNDLED_CHAT),
        "models" => Some(include_bytes!("../../../plugins/models/package.json")),
        "memory" => Some(include_bytes!("../../../plugins/memory/package.json")),
        _ => None,
    }
}

fn supported(id: &str) -> bool {
    bundled(id).is_some()
}

const CONTEXT: &[u8] = b"my-simple-ai:plugin-catalog:v3\0";
const CATALOG: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-desktop.signed.json";
const TAGS: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags";
const MAX_CATALOG: usize = 64 * 1024;
const MAX_PACKAGE: usize = 2 * 1024 * 1024;
const MAX_RECEIPT: usize = (MAX_PACKAGE.div_ceil(3) + MAX_CATALOG.div_ceil(3)) * 4 + 128;
const BAD_CATALOG: &str =
    "Не удалось проверить подписанный каталог плагинов. Обновите список и повторите.";
const BAD_PACKAGE: &str =
    "Пакет плагина повреждён или несовместим. Обновите список и повторите установку.";
const STORAGE: &str =
    "Не удалось прочитать или сохранить пакет. Проверьте доступ к папке данных приложения.";
const INACTIVE: &str = "Сначала подключите плагин в настройках.";
const CHANGED: &str = "Плагин изменился во время установки. Обновите список и повторите.";
type Result<T> = std::result::Result<T, String>;

// Concurrent downloads share a token. A successful mutation invalidates it for that ID only.
#[derive(Default)]
pub struct ReleasePlugins(Mutex<BTreeMap<String, Weak<()>>>);

impl ReleasePlugins {
    fn pending(&self) -> Result<MutexGuard<'_, BTreeMap<String, Weak<()>>>> {
        self.0.lock().map_err(|_| STORAGE.into())
    }

    fn begin(&self, id: &str) -> Result<Arc<()>> {
        if !supported(id) {
            return Err(BAD_PACKAGE.into());
        }
        let mut pending = self.pending()?;
        pending.retain(|_, token| token.strong_count() > 0);
        if let Some(token) = pending.get(id).and_then(Weak::upgrade) {
            return Ok(token);
        }
        let token = Arc::new(());
        pending.insert(id.to_owned(), Arc::downgrade(&token));
        Ok(token)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    plugins: Vec<Offer>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    id: String,
    version: String,
    sha256: String,
    label: String,
    description: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PluginInterface {
    icon_path: String,
    target: String,
    pub(crate) provides: Vec<String>,
    pub(crate) uses: Vec<String>,
}

impl PluginInterface {
    fn valid(&self) -> bool {
        matches!(self.target.as_str(), "settings" | "workspace")
            && self.icon_path.starts_with(['M', 'm'])
            && self.icon_path.len() <= 2048
            && self
                .icon_path
                .bytes()
                .all(|b| b.is_ascii_digit() || b"MmLlHhVvCcSsQqTtAaZz., -".contains(&b))
            && self
                .provides
                .iter()
                .chain(&self.uses)
                .all(|name| validate_id(name).is_ok())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Package {
    api_version: u32,
    pub(crate) sidebar: Option<PluginInterface>,
    id: String,
    version: String,
    script: String,
    style: String,
    files: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    enabled: bool,
    catalog: String,
    package: String,
}

#[derive(Serialize)]
pub struct Installed {
    id: String,
    version: String,
    label: String,
    description: String,
    enabled: bool,
    sidebar: Option<PluginInterface>,
}

impl Offer {
    fn installed(self, enabled: bool, sidebar: Option<PluginInterface>) -> Installed {
        Installed {
            id: self.id,
            version: self.version,
            label: self.label,
            description: self.description,
            enabled,
            sidebar,
        }
    }
}

struct Checked {
    receipt: Receipt,
    info: Installed,
    package: Package,
}

fn validate_id(id: &str) -> Result<()> {
    if id.len() > 40
        || !id.starts_with(|c: char| c.is_ascii_lowercase())
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || matches!(id, "con" | "aux" | "nul" | "prn")
        || (id.len() == 4
            && (id.starts_with("com") || id.starts_with("lpt"))
            && id.as_bytes()[3].is_ascii_digit())
    {
        return Err(BAD_PACKAGE.into());
    }
    Ok(())
}

fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map(|p| p.join("plugins").join("packages-v3"))
        .map_err(|_| STORAGE.into())
}

fn receipt_file(dir: &Path, id: &str) -> Result<PathBuf> {
    if !supported(id) {
        return Err(BAD_PACKAGE.into());
    }
    Ok(dir.join(format!("{id}.json")))
}

fn trusted_key() -> Result<Vec<u8>> {
    b64(
        include_str!("../../../plugins/catalog-publisher.pub").trim(),
        32,
    )
    .filter(|key| key.len() == 32)
    .ok_or_else(|| BAD_CATALOG.into())
}

fn entries(key: &[u8], envelope: &[u8]) -> Result<Vec<Offer>> {
    if envelope.len() > MAX_CATALOG {
        return Err(BAD_CATALOG.into());
    }
    let envelope: Envelope = serde_json::from_slice(envelope).map_err(|_| BAD_CATALOG)?;
    let payload = b64(&envelope.payload, 32 * 1024).ok_or(BAD_CATALOG)?;
    let signature = b64(&envelope.signature, 64).ok_or(BAD_CATALOG)?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&[CONTEXT, payload.as_slice()].concat(), &signature)
        .map_err(|_| BAD_CATALOG)?;
    let catalog: Catalog = serde_json::from_slice(&payload).map_err(|_| BAD_CATALOG)?;
    if catalog.schema_version != 3 || catalog.plugins.len() > MAX_CATALOG_ENTRIES {
        return Err(BAD_CATALOG.into());
    }
    let mut ids = HashSet::new();
    for offer in &catalog.plugins {
        if validate_id(&offer.id).is_err()
            || !ids.insert(&offer.id)
            || parse_version(&offer.version).is_none()
            || !label_ok(&offer.label, 48)
            || !label_ok(&offer.description, 240)
            || offer.sha256.len() != 64
            || !offer
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD_CATALOG.into());
        }
    }
    Ok(catalog
        .plugins
        .into_iter()
        .filter(|offer| supported(&offer.id))
        .collect())
}

fn authenticated_offer(id: &str, key: &[u8], catalog: &[u8], bytes: &[u8]) -> Result<Offer> {
    let offer = entries(key, catalog)?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(BAD_PACKAGE)?;
    if bytes.len() > MAX_PACKAGE || hex_digest(bytes) != offer.sha256 {
        return Err(
            "Контрольная сумма пакета не совпадает. Обновите каталог и скачайте пакет снова."
                .into(),
        );
    }
    Ok(offer)
}

fn verify(id: &str, key: &[u8], catalog: &[u8], bytes: &[u8]) -> Result<(Offer, Package)> {
    let offer = authenticated_offer(id, key, catalog, bytes)?;
    if id == "chat" && parse_version(&offer.version) < Some(MIN_CHAT_VERSION) {
        return Err(BAD_PACKAGE.into());
    }
    validate_package(offer, bytes)
}

fn validate_package(offer: Offer, bytes: &[u8]) -> Result<(Offer, Package)> {
    let pkg: Package = serde_json::from_slice(bytes).map_err(|_| BAD_PACKAGE)?;
    if !matches!(pkg.api_version, 1 | 2)
        || pkg.id != offer.id
        || !pkg.files.is_empty()
        || pkg.version != offer.version
        || pkg.script.trim().is_empty()
    {
        return Err(BAD_PACKAGE.into());
    }
    if pkg.api_version == 2 {
        if !pkg.sidebar.as_ref().is_some_and(|ui| ui.valid()) {
            return Err(BAD_PACKAGE.into());
        }
        return Ok((offer, pkg));
    }
    if pkg.sidebar.is_some() {
        return Err(BAD_PACKAGE.into());
    }
    Ok((offer, pkg))
}

fn load(file: &Path, id: &str, key: &[u8]) -> Result<Option<Checked>> {
    let input = match fs::File::open(file) {
        Ok(input) => input,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(STORAGE.into()),
    };
    let mut raw = Vec::new();
    input
        .take((MAX_RECEIPT + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| STORAGE)?;
    if raw.len() > MAX_RECEIPT {
        return Err(BAD_PACKAGE.into());
    }
    let receipt: Receipt = serde_json::from_slice(&raw).map_err(|_| BAD_PACKAGE)?;
    let envelope = b64(&receipt.catalog, MAX_CATALOG).ok_or(BAD_PACKAGE)?;
    let bytes = b64(&receipt.package, MAX_PACKAGE).ok_or(BAD_PACKAGE)?;
    let offer = authenticated_offer(id, key, &envelope, &bytes)?;
    // Retain the previous activation state, but never execute an obsolete chat bundle.
    let (offer, package) = if id == "chat" && parse_version(&offer.version) < Some(MIN_CHAT_VERSION)
    {
        verify(id, key, BUNDLED_CATALOG, BUNDLED_CHAT)?
    } else {
        validate_package(offer, &bytes)?
    };
    Ok(Some(Checked {
        info: offer.installed(receipt.enabled, package.sidebar.clone()),
        receipt,
        package,
    }))
}

fn commit(file: &Path, id: &str, key: &[u8], envelope: &[u8], bytes: &[u8]) -> Result<Installed> {
    let (offer, package) = verify(id, key, envelope, bytes)?;
    let enabled = match load(file, id, key) {
        Ok(Some(prior)) => {
            if parse_version(&offer.version) <= parse_version(&prior.info.version) {
                return Err("Уже установлена эта или более новая версия плагина.".into());
            }
            prior.info.enabled
        }
        Ok(None) => true,
        Err(error) if error == STORAGE => return Err(error),
        // A newly authenticated install can repair a damaged receipt. Plugin data lives separately.
        Err(_) => true,
    };
    let receipt = Receipt {
        enabled,
        catalog: STANDARD.encode(envelope),
        package: STANDARD.encode(bytes),
    };
    crate::write_app_json(file, &receipt).map_err(|_| STORAGE)?;
    Ok(offer.installed(enabled, package.sidebar))
}

fn set_enabled(file: &Path, id: &str, key: &[u8], enabled: bool) -> Result<Installed> {
    let mut checked = load(file, id, key)?.ok_or(INACTIVE)?;
    checked.receipt.enabled = enabled;
    crate::write_app_json(file, &checked.receipt).map_err(|_| STORAGE)?;
    checked.info.enabled = enabled;
    Ok(checked.info)
}

pub(crate) fn enabled_package(app: &AppHandle, id: &str) -> Result<Package> {
    let file = receipt_file(&directory(app)?, id)?;
    load(&file, id, &trusted_key()?)?
        .filter(|v| v.info.enabled)
        .map(|v| v.package)
        .ok_or_else(|| INACTIVE.into())
}

async fn download(url: &str, limit: usize) -> Result<Vec<u8>> {
    let response = http_client(false, 20)?.get(url).send().await.map_err(|_| {
        "Не удалось подключиться к GitHub. Проверьте сеть и обновите список плагинов."
    })?;
    read_response(response, limit, "Каталог плагинов GitHub").await
}

// A response that arrived from GitHub must pass verification even if a bundled
// catalog is available. The fallback covers only an unavailable remote catalog.
async fn catalog_source() -> Result<Vec<u8>> {
    let response = match http_client(false, 10)?.get(CATALOG).send().await {
        Ok(response) if response.status().is_success() => response,
        _ => return Ok(BUNDLED_CATALOG.to_vec()),
    };
    let envelope = read_response(response, MAX_CATALOG, "Каталог плагинов GitHub").await?;
    let offers = entries(&trusted_key()?, &envelope)?;
    if offers
        .iter()
        .any(|e| e.id == "chat" && parse_version(&e.version) < Some(MIN_CHAT_VERSION))
    {
        return Ok(BUNDLED_CATALOG.to_vec());
    }
    Ok(envelope)
}

#[tauri::command]
pub async fn release_offers() -> Result<Vec<Offer>> {
    entries(&trusted_key()?, &catalog_source().await?)
}

#[tauri::command]
pub fn release_current(app: AppHandle) -> Result<Vec<Installed>> {
    installed_in(&directory(&app)?, &trusted_key()?)
}

fn installed_in(dir: &Path, key: &[u8]) -> Result<Vec<Installed>> {
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(STORAGE.into()),
    };
    let mut installed = Vec::new();
    for file in files {
        let file = file.map_err(|_| STORAGE)?;
        let path = file.path();
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|ext| ext != "json")
            || !supported(id)
            || !file.file_type().map_err(|_| STORAGE)?.is_file()
        {
            continue;
        }
        match load(&path, id, key) {
            Ok(Some(checked)) => installed.push(checked.info),
            Ok(None) => (),
            // Keep the remaining verified tabs accessible. A fresh install repairs a damaged receipt.
            Err(error) => eprintln!("Cannot load plugin {id}: {error}"),
        }
    }
    installed.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(installed)
}

#[tauri::command]
pub async fn release_install(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    version: String,
) -> Result<Installed> {
    let start = host.begin(&id)?;
    parse_version(&version).ok_or(BAD_PACKAGE)?;
    let key = trusted_key()?;
    let envelope = catalog_source().await?;
    if !entries(&key, &envelope)?
        .iter()
        .any(|e| e.id == id && e.version == version)
    {
        return Err(CHANGED.into());
    }
    if let Some(bytes) = bundled(&id).filter(|data| verify(&id, &key, &envelope, data).is_ok()) {
        return finish_install(&app, &host, &id, start, &key, &envelope, bytes);
    }
    let url = format!("{TAGS}/plugin-{id}-v{version}/plugins/{id}/package.json");
    let bytes = download(&url, MAX_PACKAGE).await?;
    finish_install(&app, &host, &id, start, &key, &envelope, &bytes)
}

#[tauri::command]
pub async fn release_install_file(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    source: String,
) -> Result<Installed> {
    if source.len() > MAX_PACKAGE {
        return Err(BAD_PACKAGE.into());
    }
    // Nothing from this file becomes usable until commit verifies the signed catalog and exact bytes.
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    let identity: Identity = serde_json::from_str(&source).map_err(|_| BAD_PACKAGE)?;
    let start = host.begin(&identity.id)?;
    let envelope = catalog_source().await?;
    finish_install(
        &app,
        &host,
        &identity.id,
        start,
        &trusted_key()?,
        &envelope,
        source.as_bytes(),
    )
}

fn finish_install(
    app: &AppHandle,
    host: &ReleasePlugins,
    id: &str,
    start: Arc<()>,
    key: &[u8],
    envelope: &[u8],
    bytes: &[u8],
) -> Result<Installed> {
    let mut pending = host.pending()?;
    if !pending
        .get(id)
        .is_some_and(|token| token.ptr_eq(&Arc::downgrade(&start)))
    {
        return Err(CHANGED.into());
    }
    let result = commit(
        &receipt_file(&directory(app)?, id)?,
        id,
        key,
        envelope,
        bytes,
    )?;
    pending.remove(id);
    Ok(result)
}

#[tauri::command]
pub fn release_enable(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    enabled: bool,
) -> Result<Installed> {
    let mut pending = host.pending()?;
    let info = set_enabled(
        &receipt_file(&directory(&app)?, &id)?,
        &id,
        &trusted_key()?,
        enabled,
    )?;
    pending.remove(&id);
    Ok(info)
}

#[tauri::command]
pub fn release_remove(app: AppHandle, host: State<'_, ReleasePlugins>, id: String) -> Result<()> {
    let mut pending = host.pending()?;
    remove_receipt(&directory(&app)?, &id)?;
    pending.remove(&id);
    Ok(())
}

fn remove_receipt(dir: &Path, id: &str) -> Result<()> {
    match fs::remove_file(receipt_file(dir, id)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(STORAGE.into()),
    }
}

fn asset_route(path: &str) -> Option<(&str, &str)> {
    let (id, asset) = path.strip_prefix('/')?.split_once('/')?;
    (supported(id) && matches!(asset, "index.html" | "plugin.js" | "plugin.css"))
        .then_some((id, asset))
}

pub fn release_asset(app: &AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = Response::builder()
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer");
    let lookup = asset_route(request.uri().path())
        .filter(|_| *request.method() == Method::GET && request.uri().query().is_none())
        .filter(|(_, name)| {
            *name != "index.html"
                || request
                    .headers()
                    .get("sec-fetch-dest")
                    .is_none_or(|v| v == "iframe")
        })
        .and_then(|(id, name)| enabled_package(app, id).ok().map(|pkg| (id, name, pkg)));
    let Some((id, name, pkg)) = lookup else {
        return response.status(404).body(Vec::new()).unwrap();
    };
    // Sandboxed documents have an opaque origin. Permit only this plugin's two fixed files.
    let sources = |name| {
        format!("http://msa-plugin.localhost/{id}/{name} https://msa-plugin.localhost/{id}/{name} msa-plugin://localhost/{id}/{name}")
    };
    let mut random = [0; 16];
    if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random).is_err() {
        return response.status(500).body(Vec::new()).unwrap();
    }
    let nonce = STANDARD.encode(random);
    let csp = format!("default-src 'none'; script-src {}; style-src {} 'nonce-{nonce}'; img-src blob:; form-action 'none'; base-uri 'none'; frame-ancestors http://tauri.localhost https://tauri.localhost tauri://localhost; sandbox allow-scripts allow-forms", sources("plugin.js"), sources("plugin.css"));
    let (kind, body) = match name {
        "plugin.js" => ("text/javascript; charset=utf-8", pkg.script),
        "plugin.css" => ("text/css; charset=utf-8", pkg.style),
        _ => (
            "text/html; charset=utf-8",
            format!(
                r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="plugin.css"><script nonce="{nonce}" defer src="plugin.js"></script></head><body><div id="app"></div></body></html>"#
            ),
        ),
    };
    response
        .header("Content-Security-Policy", csp)
        .header("Content-Type", kind)
        .header("Access-Control-Allow-Origin", "null")
        .body(body.into_bytes())
        .unwrap()
}

#[cfg(test)]
#[path = "../../../tests/native-release-plugins.rs"]
mod tests;
