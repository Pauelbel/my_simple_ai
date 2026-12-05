use crate::models_host::{b64, hex_digest, http_client, label_ok, parse_version, read_response};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use tauri::{
    http::{Method, Request, Response},
    AppHandle, Manager, State,
};

const IDS: [&str; 4] = ["models", "chat", "memory", "autotests"];
pub(crate) const QA_FILES: [&str; 6] = [
    "runner.py",
    "qa_suite.py",
    "auth_run.py",
    "demo_recorder.py",
    "report_export.py",
    "requirements.txt",
];
const CONTEXT: &[u8] = b"my-simple-ai:plugin-catalog:v3\0";
const CATALOG: &str = "https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/heads/master/plugins/catalog-v3.signed.json";
const TAGS: &str = "https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/tags";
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

// Each generation serializes the final commit with enable/remove and invalidates downloads
// which started before another user action on that plugin.
#[derive(Default)]
pub struct ReleasePlugins(Mutex<[u64; IDS.len()]>);

impl ReleasePlugins {
    fn generations(&self) -> Result<MutexGuard<'_, [u64; IDS.len()]>> {
        self.0.lock().map_err(|_| STORAGE.into())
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Package {
    api_version: u32,
    id: String,
    version: String,
    script: String,
    style: String,
    pub(crate) files: BTreeMap<String, String>,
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
}

impl Offer {
    fn installed(self, enabled: bool) -> Installed {
        Installed {
            id: self.id,
            version: self.version,
            label: self.label,
            description: self.description,
            enabled,
        }
    }
}

struct Checked {
    receipt: Receipt,
    info: Installed,
    package: Package,
}

fn index(id: &str) -> Result<usize> {
    IDS.iter()
        .position(|v| *v == id)
        .ok_or_else(|| BAD_PACKAGE.into())
}

fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map(|p| p.join("plugins").join("packages-v3"))
        .map_err(|_| STORAGE.into())
}

fn receipt_file(dir: &Path, id: &str) -> Result<PathBuf> {
    index(id)?;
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
    if catalog.schema_version != 3 || catalog.plugins.len() > IDS.len() {
        return Err(BAD_CATALOG.into());
    }
    let mut ids = HashSet::new();
    for offer in &catalog.plugins {
        if !IDS.contains(&offer.id.as_str())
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
    Ok(catalog.plugins)
}

fn verify(id: &str, key: &[u8], catalog: &[u8], bytes: &[u8]) -> Result<(Offer, Package)> {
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
    let pkg: Package = serde_json::from_slice(bytes).map_err(|_| BAD_PACKAGE)?;
    if pkg.api_version != 1
        || pkg.id != id
        || pkg.version != offer.version
        || pkg.script.trim().is_empty()
    {
        return Err(BAD_PACKAGE.into());
    }
    let expected: &[&str] = if id == "autotests" { &QA_FILES } else { &[] };
    if pkg.files.len() != expected.len()
        || !expected
            .iter()
            .all(|name| pkg.files.get(*name).is_some_and(|s| !s.trim().is_empty()))
    {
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
    let (offer, package) = verify(id, key, &envelope, &bytes)?;
    Ok(Some(Checked {
        info: offer.installed(receipt.enabled),
        receipt,
        package,
    }))
}

fn commit(file: &Path, id: &str, key: &[u8], envelope: &[u8], bytes: &[u8]) -> Result<Installed> {
    let (offer, _) = verify(id, key, envelope, bytes)?;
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
    Ok(offer.installed(enabled))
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
        _ => return Ok(include_bytes!("../../../plugins/catalog-v3.signed.json").to_vec()),
    };
    read_response(response, MAX_CATALOG, "Каталог плагинов GitHub").await
}

#[tauri::command]
pub async fn release_offers() -> Result<Vec<Offer>> {
    entries(&trusted_key()?, &catalog_source().await?)
}

#[tauri::command]
pub fn release_current(app: AppHandle) -> Result<Vec<Installed>> {
    let dir = directory(&app)?;
    let key = trusted_key()?;
    let mut installed = Vec::new();
    for id in IDS {
        match load(&receipt_file(&dir, id)?, id, &key) {
            Ok(Some(checked)) => installed.push(checked.info),
            Ok(None) => (),
            // Keep the remaining verified tabs accessible. A fresh install repairs a damaged receipt.
            Err(error) => eprintln!("Cannot load plugin {id}: {error}"),
        }
    }
    Ok(installed)
}

#[tauri::command]
pub async fn release_install(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    version: String,
) -> Result<Installed> {
    let slot = index(&id)?;
    parse_version(&version).ok_or(BAD_PACKAGE)?;
    let start = host.generations()?[slot];
    let key = trusted_key()?;
    let envelope = catalog_source().await?;
    if !entries(&key, &envelope)?
        .iter()
        .any(|e| e.id == id && e.version == version)
    {
        return Err(CHANGED.into());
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
    // This value selects an allowlisted slot. No contents become usable until commit verifies the signature and exact bytes.
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    let identity: Identity = serde_json::from_str(&source).map_err(|_| BAD_PACKAGE)?;
    let slot = index(&identity.id)?;
    let start = host.generations()?[slot];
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
    start: u64,
    key: &[u8],
    envelope: &[u8],
    bytes: &[u8],
) -> Result<Installed> {
    let slot = index(id)?;
    let mut generations = host.generations()?;
    if start != generations[slot] {
        return Err(CHANGED.into());
    }
    let result = commit(
        &receipt_file(&directory(app)?, id)?,
        id,
        key,
        envelope,
        bytes,
    )?;
    generations[slot] += 1;
    Ok(result)
}

#[tauri::command]
pub fn release_enable(
    app: AppHandle,
    host: State<'_, ReleasePlugins>,
    id: String,
    enabled: bool,
) -> Result<Installed> {
    let slot = index(&id)?;
    let mut generations = host.generations()?;
    let info = set_enabled(
        &receipt_file(&directory(&app)?, &id)?,
        &id,
        &trusted_key()?,
        enabled,
    )?;
    generations[slot] += 1;
    Ok(info)
}

#[tauri::command]
pub fn release_remove(app: AppHandle, host: State<'_, ReleasePlugins>, id: String) -> Result<()> {
    let slot = index(&id)?;
    let mut generations = host.generations()?;
    remove_receipt(&directory(&app)?, &id)?;
    generations[slot] += 1;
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
    (IDS.contains(&id) && matches!(asset, "index.html" | "plugin.js" | "plugin.css"))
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
    let csp = format!("default-src 'none'; script-src {}; style-src {}; form-action 'none'; base-uri 'none'; frame-ancestors http://tauri.localhost https://tauri.localhost tauri://localhost; sandbox allow-scripts allow-forms", sources("plugin.js"), sources("plugin.css"));
    let (kind, body) = match name {
        "plugin.js" => ("text/javascript; charset=utf-8", pkg.script),
        "plugin.css" => ("text/css; charset=utf-8", pkg.style),
        _ => ("text/html; charset=utf-8", r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="plugin.css"><script defer src="plugin.js"></script></head><body><div id="app"></div></body></html>"#.to_string()),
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
