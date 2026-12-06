use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Manager, State};

const SIGNING_CONTEXT: &[u8] = b"my-simple-ai:plugin-catalog:v2\0";
const CATALOG: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-v2.signed.json";
const TAGS: &str = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags";
const MAX_DOWNLOAD: usize = 64 * 1024;
const MAX_STORE: usize = 192 * 1024;
const BAD_SIGNATURE: &str = "Не удалось проверить подпись каталога плагинов.";
const BAD_PACKAGE: &str = "Пакет «Модели» повреждён или несовместим с приложением.";
const STORAGE_ERROR: &str = "Не удалось обратиться к хранилищу плагина «Модели».";
const NOT_ENABLED: &str = "Сначала подключите плагин «Модели» в настройках.";
const BAD_ENDPOINT: &str = "Введите локальный адрес HTTP, например http://127.0.0.1:11434.";

type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
pub struct ModelsHost(Mutex<()>);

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
    plugins: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    version: String,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    label: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Descriptor {
    api_version: u32,
    id: String,
    version: String,
    settings_tab: Tab,
    capabilities: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPackage {
    enabled: bool,
    catalog: String,
    package: String,
}

#[derive(Serialize)]
pub struct Installed {
    version: String,
    enabled: bool,
    tab: Tab,
}

pub(crate) fn parse_version(input: &str) -> Option<[u16; 3]> {
    let mut out = [0; 3];
    let mut parts = input.split('.');
    for value in &mut out {
        let p = parts.next()?;
        if p.is_empty()
            || p.len() > 4
            || p.len() > 1 && p.starts_with('0')
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *value = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn pkg_url(version: &str) -> Result<String> {
    parse_version(version).ok_or(BAD_PACKAGE)?;
    Ok(format!(
        "{TAGS}/plugin-models-v{version}/plugins/models/plugin.json"
    ))
}

pub(crate) fn b64(input: &str, limit: usize) -> Option<Vec<u8>> {
    if input.len() > limit.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(input).ok()?;
    (bytes.len() <= limit && STANDARD.encode(&bytes) == input).then_some(bytes)
}

fn trusted_key() -> Result<Vec<u8>> {
    let raw = option_env!("MSA_MODELS_CATALOG_PUBLIC_KEY").and_then(|v| b64(v, 32));
    raw.filter(|v| v.len() == 32)
        .ok_or_else(|| "В этой сборке не настроен доверенный ключ каталога.".into())
}

fn catalog_entry(key: &[u8], raw: &[u8]) -> Result<Option<Entry>> {
    if raw.len() > MAX_DOWNLOAD {
        return Err(BAD_SIGNATURE.into());
    }
    let envelope: Envelope = serde_json::from_slice(raw).map_err(|_| BAD_SIGNATURE)?;
    let payload = b64(&envelope.payload, 32 * 1024).ok_or(BAD_SIGNATURE)?;
    let signature = b64(&envelope.signature, 64).ok_or(BAD_SIGNATURE)?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&[SIGNING_CONTEXT, payload.as_slice()].concat(), &signature)
        .map_err(|_| BAD_SIGNATURE)?;
    let catalog: Catalog = serde_json::from_slice(&payload).map_err(|_| BAD_PACKAGE)?;
    if catalog.schema_version != 2 || catalog.plugins.len() > 24 {
        return Err(BAD_PACKAGE.into());
    }
    let mut found = None;
    for item in catalog.plugins {
        if item.id != "models" {
            continue;
        }
        if found.is_some()
            || parse_version(&item.version).is_none()
            || item.sha256.len() != 64
            || !item
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD_PACKAGE.into());
        }
        found = Some(item);
    }
    Ok(found)
}

pub(crate) fn hex_digest(raw: &[u8]) -> String {
    digest::digest(&digest::SHA256, raw)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn label_ok(label: &str, max: usize) -> bool {
    !label.trim().is_empty() && label.encode_utf16().count() <= max &&
        !label.chars().any(|c| matches!(c, '\u{0000}'..='\u{001f}' | '\u{007f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

fn verify_package(key: &[u8], envelope: &[u8], raw: &[u8]) -> Result<Descriptor> {
    let item = catalog_entry(key, envelope)?.ok_or(BAD_PACKAGE)?;
    if raw.len() > MAX_DOWNLOAD || hex_digest(raw) != item.sha256 {
        return Err("Не удалось проверить контрольную сумму пакета «Модели».".into());
    }
    let data: Descriptor = serde_json::from_slice(raw).map_err(|_| BAD_PACKAGE)?;
    if data.api_version != 1
        || data.id != item.id
        || data.version != item.version
        || data.capabilities != ["models.local"]
        || !label_ok(&data.settings_tab.label, 48)
        || !label_ok(&data.settings_tab.description, 240)
    {
        return Err(BAD_PACKAGE.into());
    }
    Ok(data)
}

fn load_install(file: &Path, key: &[u8]) -> Result<Option<(StoredPackage, Installed)>> {
    let input = match fs::File::open(file) {
        Ok(input) => input,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(STORAGE_ERROR.into()),
    };
    let mut raw = Vec::new();
    input
        .take((MAX_STORE + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| STORAGE_ERROR)?;
    if raw.len() > MAX_STORE {
        return Err(BAD_PACKAGE.into());
    }
    let record: StoredPackage = serde_json::from_slice(&raw).map_err(|_| BAD_PACKAGE)?;
    let envelope = b64(&record.catalog, MAX_DOWNLOAD).ok_or(BAD_PACKAGE)?;
    let package = b64(&record.package, MAX_DOWNLOAD).ok_or(BAD_PACKAGE)?;
    let verified = verify_package(key, &envelope, &package)?;
    let info = Installed {
        version: verified.version,
        enabled: record.enabled,
        tab: verified.settings_tab,
    };
    Ok(Some((record, info)))
}

fn require_enabled(file: &Path, key: &[u8]) -> Result<()> {
    match load_install(file, key)? {
        Some((_, info)) if info.enabled => Ok(()),
        _ => Err(NOT_ENABLED.into()),
    }
}

fn app_file(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map(|root| root.join("plugins").join("models.package.json"))
        .map_err(|_| STORAGE_ERROR.into())
}

pub(crate) fn http_client(loopback: bool, seconds: u64) -> Result<reqwest::Client> {
    // Match the existing updater TLS provider; do not enable another provider.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let mut client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(seconds));
    if loopback {
        client = client.no_proxy();
    }
    client
        .build()
        .map_err(|_| "Не удалось открыть HTTP-подключение.".into())
}

pub(crate) async fn read_response(
    mut response: reqwest::Response,
    limit: usize,
    source: &str,
) -> Result<Vec<u8>> {
    if !response.status().is_success() {
        return Err(format!("{source}: HTTP {}.", response.status().as_u16()));
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(format!("{source}: ответ слишком большой."));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| format!("{source} не вернул полный ответ."))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(format!("{source}: ответ слишком большой."));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn download(url: &str) -> Result<Vec<u8>> {
    let response = http_client(false, 10)?
        .get(url)
        .send()
        .await
        .map_err(|_| "Не удалось подключиться к GitHub.")?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(
            "GitHub не нашёл каталог или пакет «Модели». Попробуйте обновить список позже.".into(),
        );
    }
    read_response(response, MAX_DOWNLOAD, "GitHub").await
}

#[tauri::command]
pub async fn plugin_models_offer() -> Result<Option<String>> {
    let key = trusted_key()?;
    let envelope = download(CATALOG).await?;
    Ok(catalog_entry(&key, &envelope)?.map(|e| e.version))
}

#[tauri::command]
pub fn plugin_models_current(
    app: AppHandle,
    host: State<'_, ModelsHost>,
) -> Result<Option<Installed>> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    let file = app_file(&app)?;
    if !file.try_exists().map_err(|_| STORAGE_ERROR)? {
        return Ok(None);
    }
    Ok(load_install(&file, &trusted_key()?)?.map(|(_, info)| info))
}

#[tauri::command]
pub async fn plugin_models_install(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    version: String,
) -> Result<Installed> {
    let url = pkg_url(&version)?;
    let key = trusted_key()?;
    let envelope = download(CATALOG).await?;
    if catalog_entry(&key, &envelope)?.is_none_or(|e| e.version != version) {
        return Err("Предложение изменилось. Обновите список плагинов.".into());
    }
    let raw = download(&url).await?;
    let file = app_file(&app)?;
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    commit_install(&file, &key, &envelope, &raw)
}

fn commit_install(file: &Path, key: &[u8], envelope: &[u8], raw: &[u8]) -> Result<Installed> {
    let descriptor = verify_package(key, envelope, raw)?;
    if let Some((_, existing)) = load_install(file, key)? {
        if parse_version(&descriptor.version) <= parse_version(&existing.version) {
            return Err("Уже установлена эта или более новая версия «Моделей».".into());
        }
    }
    let record = StoredPackage {
        enabled: true,
        catalog: STANDARD.encode(envelope),
        package: STANDARD.encode(raw),
    };
    crate::write_app_json(file, &record).map_err(|_| STORAGE_ERROR)?;
    Ok(Installed {
        version: descriptor.version,
        enabled: true,
        tab: descriptor.settings_tab,
    })
}

#[tauri::command]
pub fn plugin_models_enable(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    enabled: bool,
) -> Result<Installed> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    let file = app_file(&app)?;
    let (mut record, mut info) = load_install(&file, &trusted_key()?)?.ok_or(NOT_ENABLED)?;
    record.enabled = enabled;
    crate::write_app_json(&file, &record).map_err(|_| STORAGE_ERROR)?;
    info.enabled = enabled;
    Ok(info)
}

#[tauri::command]
pub fn plugin_models_remove(app: AppHandle, host: State<'_, ModelsHost>) -> Result<()> {
    let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
    match fs::remove_file(app_file(&app)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(STORAGE_ERROR.into()),
    }
}

fn normalize_endpoint(server: &str) -> Result<String> {
    if server.len() > 256 {
        return Err(BAD_ENDPOINT.into());
    }
    let address = server
        .trim()
        .strip_prefix("http://")
        .ok_or(BAD_ENDPOINT)?
        .trim_end_matches('/');
    let address = address.strip_suffix("/v1").unwrap_or(address);
    let (host, port) = match address.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (address, None),
    };
    if host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
        return Err(BAD_ENDPOINT.into());
    }
    let port = match port {
        None => String::new(),
        Some(port)
            if !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let number: u16 = port.parse().map_err(|_| BAD_ENDPOINT)?;
            if number == 0 {
                return Err(BAD_ENDPOINT.into());
            }
            format!(":{number}")
        }
        _ => return Err(BAD_ENDPOINT.into()),
    };
    Ok(format!("http://127.0.0.1{port}/v1"))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelAction {
    List,
    Probe,
    Reply,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChatMessage {
    role: String,
    content: String,
}

fn check_messages(messages: &[ChatMessage]) -> Result<()> {
    let valid = (1..=36).contains(&messages.len())
        && messages
            .last()
            .is_some_and(|m| m.role == "user" && !m.content.trim().is_empty())
        && messages
            .iter()
            .all(|m| matches!(m.role.as_str(), "user" | "assistant" | "system"))
        && messages
            .iter()
            .map(|m| m.content.encode_utf16().count())
            .sum::<usize>()
            <= 96_000;
    if valid {
        Ok(())
    } else {
        Err(
            "Нужно сообщение пользователя. Сократите длинную переписку или начните новый диалог."
                .into(),
        )
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ModelReply {
    List(Vec<String>),
    Probe(String),
}

async fn model_request(
    action: ModelAction,
    server: &str,
    model: Option<&str>,
) -> Result<ModelReply> {
    request_with_messages(action, server, model, None, &[]).await
}

pub(crate) async fn request_with_messages(
    action: ModelAction,
    server: &str,
    model: Option<&str>,
    messages: Option<&[ChatMessage]>,
    images: &[String],
) -> Result<ModelReply> {
    let endpoint = normalize_endpoint(server)?;
    let client = http_client(
        true,
        if matches!(action, ModelAction::Reply) {
            120
        } else {
            30
        },
    )?;
    let value = match action {
        ModelAction::List => model_json(client.get(format!("{endpoint}/models"))).await?,
        ModelAction::Probe | ModelAction::Reply => {
            let name = model
                .filter(|v| label_ok(v, 200))
                .ok_or("Сначала выберите модель.")?;
            let probe = [ChatMessage {
                role: "user".into(),
                content: "Ответь одним словом: готово.".into(),
            }];
            let (dialogue, tokens) = if matches!(action, ModelAction::Reply) {
                let dialogue = messages.unwrap_or_default();
                check_messages(dialogue)?;
                (dialogue, 1024)
            } else {
                (probe.as_slice(), 256)
            };
            let mut dialogue = serde_json::json!(dialogue);
            if let Some(last) = dialogue
                .as_array_mut()
                .and_then(|rows| rows.last_mut())
                .filter(|_| !images.is_empty())
            {
                let mut parts = vec![serde_json::json!({"type":"text", "text": last["content"]})];
                parts.extend(
                    images.iter().map(
                        |url| serde_json::json!({"type":"image_url", "image_url":{"url":url}}),
                    ),
                );
                last["content"] = serde_json::Value::Array(parts);
            }
            let request = |max_tokens| {
                client
                .post(format!("{endpoint}/chat/completions"))
                .json(&serde_json::json!({
                    "model": name, "messages": dialogue, "stream": false, "max_tokens": max_tokens,
                }))
            };
            let first = model_json(request(tokens)).await?;
            let choice = &first["choices"][0];
            // Some local models use their first output tokens for reasoning.
            if matches!(action, ModelAction::Probe)
                && choice["finish_reason"] == "length"
                && choice["message"]["content"]
                    .as_str()
                    .is_none_or(|s| s.trim().is_empty())
            {
                model_json(request(1024)).await?
            } else {
                first
            }
        }
    };
    match action {
        ModelAction::List => {
            let list = value["data"]
                .as_array()
                .ok_or("Сервер не вернул список моделей.")?;
            let mut ids = Vec::new();
            for id in list
                .iter()
                .filter_map(|row| row["id"].as_str())
                .filter(|id| label_ok(id, 200))
            {
                if !ids.iter().any(|v| v == id) {
                    ids.push(id.to_owned());
                }
                if ids.len() == 128 {
                    break;
                }
            }
            Ok(ModelReply::List(ids))
        }
        ModelAction::Probe | ModelAction::Reply => {
            let reply = value["choices"][0]["message"]["content"]
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or("Модель не вернула текст ответа.")?;
            if matches!(action, ModelAction::Reply) {
                if reply.encode_utf16().count() > 24_000 {
                    return Err(
                        "Ответ модели слишком длинный. Попросите более короткий ответ.".into(),
                    );
                }
                Ok(ModelReply::Probe(reply.to_owned()))
            } else {
                Ok(ModelReply::Probe(reply.chars().take(500).collect()))
            }
        }
    }
}

async fn model_json(request: reqwest::RequestBuilder) -> Result<serde_json::Value> {
    let response = request.send().await.map_err(|_| {
        "Локальный сервер недоступен. Проверьте адрес и убедитесь, что сервер запущен."
    })?;
    let bytes = read_response(response, 256 * 1024, "Локальный сервер").await?;
    serde_json::from_slice(&bytes).map_err(|_| "Локальный сервер не вернул JSON.".into())
}

#[tauri::command]
pub async fn plugin_models_request(
    app: AppHandle,
    host: State<'_, ModelsHost>,
    action: ModelAction,
    server: String,
    model: Option<String>,
) -> Result<ModelReply> {
    {
        let _guard = host.0.lock().map_err(|_| STORAGE_ERROR)?;
        require_enabled(&app_file(&app)?, &trusted_key()?)?;
    }
    model_request(action, &server, model.as_deref()).await
}

#[cfg(test)]
#[path = "../../../tests/native-models-host.rs"]
mod tests;
