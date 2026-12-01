use crate::chat_images;
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::future::{AbortHandle, Abortable};
use reqwest::{redirect::Policy, Client, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use std::{collections::HashMap, sync::Mutex};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use zeroize::Zeroizing;

mod output_guard;
mod stream;
use stream::Progress;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Provider {
    Ollama,
    LlamaCpp,
    OpenAi,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConnection {
    provider: Provider,
    server: String,
    api_key: Option<String>,
    #[cfg(windows)]
    profile_id: Option<String>,
    protected_key: Option<String>,
}

fn server_url(server: &str) -> Result<Url, String> {
    let invalid = "Введите HTTP или HTTPS адрес сервера модели без логина, пароля и параметров.";
    let url = Url::parse(server.trim()).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid.into());
    }
    Ok(url)
}

fn endpoint(server: &str, provider: Provider, chat: bool) -> Result<Url, String> {
    let mut url = server_url(server)?;
    let has_v1 = url.path().trim_end_matches('/').ends_with("/v1");
    let mut path = url
        .path_segments_mut()
        .map_err(|_| "Некорректный адрес сервера.")?;
    path.pop_if_empty();
    match provider {
        Provider::Ollama => {
            path.extend(["api", if chat { "chat" } else { "tags" }]);
        }
        Provider::LlamaCpp | Provider::OpenAi => {
            if !has_v1 {
                path.push("v1");
            }
            if chat {
                path.extend(["chat", "completions"]);
            } else {
                path.push("models");
            }
        }
    }
    drop(path);
    Ok(url)
}

fn context_endpoint(server: &str, provider: Provider, model: &str) -> Result<Option<Url>, String> {
    let mut url = server_url(server)?;
    let has_v1 = url.path().trim_end_matches('/').ends_with("/v1");
    let mut path = url
        .path_segments_mut()
        .map_err(|_| "Некорректный адрес сервера.")?;
    path.pop_if_empty();
    match provider {
        Provider::Ollama => {
            path.extend(["api", "ps"]);
        }
        Provider::LlamaCpp => {
            if has_v1 {
                path.pop();
            }
            path.push("props");
        }
        Provider::OpenAi => return Ok(None),
    }
    drop(path);
    if matches!(provider, Provider::LlamaCpp) {
        url.query_pairs_mut().append_pair("model", model);
    }
    Ok(Some(url))
}

impl ModelConnection {
    #[cfg(windows)]
    fn key_binding(&self, app: &AppHandle) -> Result<Vec<u8>, String> {
        let id = self
            .profile_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or("Не выбрано подключение для ключа API.")?;
        let server = server_url(&self.server)?;
        serde_json::to_vec(&(
            app.config().identifier.as_str(),
            id,
            self.provider,
            server.as_str(),
        ))
        .map_err(|_| "Не удалось привязать ключ к подключению.".into())
    }

    fn authorize(
        &self,
        _app: &AppHandle,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, String> {
        #[cfg(windows)]
        let restored;
        let key = if let Some(ciphertext) = &self.protected_key {
            #[cfg(windows)]
            {
                restored = crate::model_key::unprotect(ciphertext, &self.key_binding(_app)?)?;
                restored.as_str()
            }
            #[cfg(not(windows))]
            {
                let _ = ciphertext;
                return Err("Сохранённый ключ доступен в профиле Windows.".into());
            }
        } else if let Some(key) = self
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            key
        } else {
            return Ok(request);
        };
        let bearer = Zeroizing::new(format!("Bearer {key}"));
        let mut header = reqwest::header::HeaderValue::from_str(&bearer)
            .map_err(|_| "Ключ API содержит недопустимые символы.")?;
        header.set_sensitive(true);
        Ok(request.header(reqwest::header::AUTHORIZATION, header))
    }
}

#[cfg(windows)]
#[tauri::command]
pub fn protect_model_key(
    app: AppHandle,
    mut connection: ModelConnection,
) -> Result<String, String> {
    let binding = connection.key_binding(&app)?;
    let key = Zeroizing::new(connection.api_key.take().ok_or("Введите ключ API.")?);
    if key.trim().is_empty() {
        return Err("Введите ключ API.".into());
    }
    crate::model_key::protect(key.trim(), &binding)
}

pub struct ModelClient(Client, Mutex<HashMap<String, AbortHandle>>);

impl ModelClient {
    pub fn new() -> reqwest::Result<Self> {
        // The updater enables reqwest's TLS backend with no default crypto provider.
        let _ = rustls::crypto::ring::default_provider().install_default();
        Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .build()
            .map(|client| Self(client, Mutex::default()))
    }
}

#[derive(Deserialize)]
struct Models {
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    name: String,
    remote_host: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiModels {
    data: Vec<OpenAiModel>,
}

#[derive(Deserialize)]
struct OpenAiModel {
    id: String,
}

#[tauri::command]
pub async fn model_list(
    app: AppHandle,
    client: State<'_, ModelClient>,
    connection: ModelConnection,
) -> Result<Vec<String>, String> {
    let url = endpoint(&connection.server, connection.provider, false)?;
    let response = connection
        .authorize(&app, client.0.get(url))?
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(request_error)?;
    let mut models: Vec<String> = match connection.provider {
        Provider::Ollama => read_response::<Models>(response)
            .await?
            .models
            .into_iter()
            .filter(|model| {
                model.remote_host.as_deref().unwrap_or_default().is_empty()
                    && !model.name.ends_with(":cloud")
                    && !model.name.ends_with("-cloud")
            })
            .map(|model| model.name)
            .collect(),
        Provider::LlamaCpp | Provider::OpenAi => read_response::<OpenAiModels>(response)
            .await?
            .data
            .into_iter()
            .map(|model| model.id)
            .collect(),
    };
    models.retain(|name| !name.trim().is_empty());
    models.sort_unstable();
    models.dedup();
    Ok(models)
}

#[derive(Deserialize)]
struct LlamaProps {
    default_generation_settings: Option<LlamaGenerationSettings>,
}

#[derive(Deserialize)]
struct LlamaGenerationSettings {
    n_ctx: Option<u32>,
}

#[derive(Deserialize)]
struct OllamaRunningModels {
    models: Vec<OllamaRunningModel>,
}

#[derive(Deserialize)]
struct OllamaRunningModel {
    name: String,
    model: Option<String>,
    context_length: Option<u32>,
}

#[tauri::command]
pub async fn model_context(
    app: AppHandle,
    client: State<'_, ModelClient>,
    connection: ModelConnection,
    model: String,
) -> Result<Option<u32>, String> {
    let Some(url) = context_endpoint(&connection.server, connection.provider, &model)? else {
        return Ok(None);
    };
    let response = connection
        .authorize(&app, client.0.get(url))?
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(request_error)?;
    let capacity = match connection.provider {
        Provider::LlamaCpp => read_response::<LlamaProps>(response)
            .await?
            .default_generation_settings
            .and_then(|settings| settings.n_ctx),
        Provider::Ollama => {
            let models = read_response::<OllamaRunningModels>(response).await?.models;
            let requested = model.strip_suffix(":latest").unwrap_or(&model);
            models
                .into_iter()
                .find(|loaded| {
                    let matches =
                        |name: &str| name.strip_suffix(":latest").unwrap_or(name) == requested;
                    matches(&loaded.name) || loaded.model.as_deref().is_some_and(matches)
                })
                .and_then(|loaded| loaded.context_length)
        }
        Provider::OpenAi => None,
    };
    Ok(capacity.filter(|value| *value > 0))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    System,
    User,
    Assistant,
}

#[derive(Deserialize, Serialize)]
pub struct Message {
    role: Role,
    content: String,
}

#[derive(Deserialize)]
pub struct InputMessage {
    role: Role,
    content: String,
    #[serde(default)]
    images: Vec<String>,
}

fn request_messages(
    messages: Vec<InputMessage>,
    provider: Provider,
    root: &std::path::Path,
) -> Result<Vec<Value>, String> {
    let mut total_bytes = 0;
    messages.into_iter().map(|message| {
        if message.images.is_empty() { return Ok(json!({"role":message.role,"content":message.content})); }
        if !matches!(message.role, Role::User) || message.images.len() > chat_images::MAX_IMAGES {
            return Err("К сообщению можно прикрепить до четырёх изображений.".into());
        }
        let mut images = Vec::new();
        let ollama = matches!(provider, Provider::Ollama);
        if !ollama && !message.content.is_empty() { images.push(json!({"type":"text","text":message.content})); }
        for id in message.images {
            let bytes = chat_images::read(root, &id)?;
            total_bytes += bytes.len();
            if total_bytes > 64 * 1024 * 1024 { return Err("В контексте больше 64 МБ изображений. Начните новую беседу.".into()); }
            let mime = chat_images::mime(&bytes)?;
            let encoded = STANDARD.encode(bytes);
            images.push(if ollama { Value::String(encoded) } else {
                json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{encoded}")}})
            });
        }
        if ollama { Ok(json!({"role":"user","content":message.content,"images":images})) }
        else { Ok(json!({"role":"user","content":images})) }
    }).collect()
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Value>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_options: Option<StreamOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<OllamaChatOptions>,
}

impl ChatRequest {
    fn new(
        model: String,
        messages: Vec<Value>,
        provider: Provider,
        temperature: Option<f64>,
        structured: bool,
    ) -> Self {
        let temperature = temperature.filter(|value| (0.0..=2.0).contains(value));
        let (temperature, options, stream_options) = match provider {
            Provider::Ollama => (
                None,
                Some(OllamaChatOptions {
                    temperature,
                    num_predict: output_guard::MAX_TOKENS,
                }),
                None,
            ),
            Provider::LlamaCpp | Provider::OpenAi => (
                temperature,
                None,
                Some(StreamOptions {
                    include_usage: true,
                }),
            ),
        };
        Self {
            model,
            messages,
            stream: true,
            max_tokens: (!matches!(provider, Provider::Ollama)).then_some(output_guard::MAX_TOKENS),
            max_completion_tokens: None,
            format: (structured && matches!(provider, Provider::Ollama)).then_some("json"),
            response_format: (structured && !matches!(provider, Provider::Ollama))
                .then(|| json!({ "type": "json_object" })),
            stream_options,
            temperature,
            options,
        }
    }
}

#[derive(Serialize)]
struct OllamaChatOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    num_predict: u32,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[tauri::command]
pub fn stop_model_chat(client: State<'_, ModelClient>, request_id: String) -> Result<(), String> {
    if let Some(handle) = client
        .1
        .lock()
        .map_err(|_| "Список запросов недоступен.")?
        .get(&request_id)
    {
        handle.abort();
    }
    Ok(())
}

#[derive(Deserialize)]
struct ChatResponse {
    message: Message,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiChatResponse {
    choices: Vec<ChatResponse>,
    usage: Option<OpenAiUsage>,
}

#[derive(Deserialize)]
struct OpenAiUsage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    message: Message,
    done_reason: Option<String>,
    prompt_eval_count: Option<u32>,
    eval_count: Option<u32>,
}

#[derive(Serialize)]
pub struct ModelReply {
    message: Message,
    usage: Option<TokenUsage>,
}

#[derive(Serialize)]
pub struct TokenUsage {
    input: Option<u32>,
    output: Option<u32>,
}

#[tauri::command]
pub async fn model_chat(
    app: AppHandle,
    client: State<'_, ModelClient>,
    connection: ModelConnection,
    model: String,
    messages: Vec<InputMessage>,
    temperature: Option<f64>,
    structured: Option<bool>,
    max_output_tokens: Option<u32>,
    request_id: String,
    progress: Channel<Progress>,
) -> Result<ModelReply, String> {
    let (handle, registration) = AbortHandle::new_pair();
    {
        let mut requests = client.1.lock().map_err(|_| "Список запросов недоступен.")?;
        if requests.contains_key(&request_id) {
            return Err("Запрос уже отправлен.".into());
        }
        requests.insert(request_id.clone(), handle);
    }
    let task = async {
        progress
            .send(Progress::Waiting)
            .map_err(|_| "Окно чата закрыто.")?;
        generate(
            &app,
            &client,
            connection,
            model,
            messages,
            temperature,
            structured.unwrap_or(false),
            max_output_tokens
                .unwrap_or(output_guard::MAX_TOKENS)
                .clamp(1, output_guard::MAX_TOKENS),
            &progress,
        )
        .await
    };
    let result = Abortable::new(task, registration).await;
    client
        .1
        .lock()
        .map_err(|_| "Список запросов недоступен.")?
        .remove(&request_id);
    result.map_err(|_| "Запрос остановлен.".to_string())?
}

async fn generate(
    app: &AppHandle,
    client: &ModelClient,
    connection: ModelConnection,
    model: String,
    messages: Vec<InputMessage>,
    temperature: Option<f64>,
    structured: bool,
    max_output_tokens: u32,
    progress: &Channel<Progress>,
) -> Result<ModelReply, String> {
    if model.trim().is_empty()
        || !messages.last().is_some_and(|message| {
            matches!(message.role, Role::User)
                && (!message.content.trim().is_empty() || !message.images.is_empty())
        })
    {
        return Err("Выберите модель и введите сообщение.".into());
    }
    let with_images = messages.iter().any(|message| !message.images.is_empty());
    let image_error = "Сервер отклонил сообщение с изображением. Проверьте поддержку изображений у выбранной модели и размер вложений.";
    let mut request = ChatRequest::new(
        model,
        request_messages(messages, connection.provider, &chat_images::directory(app)?)?,
        connection.provider,
        temperature,
        structured,
    );
    if let Some(options) = &mut request.options {
        options.num_predict = max_output_tokens;
    } else {
        request.max_tokens = Some(max_output_tokens);
    }
    let url = endpoint(&connection.server, connection.provider, true)?;
    let post = |request: &ChatRequest| -> Result<_, String> {
        Ok(connection
            .authorize(app, client.0.post(url.clone()))?
            .timeout(Duration::from_secs(300))
            .json(request)
            .send())
    };
    let mut response = post(&request)?.await.map_err(request_error)?;
    // Retry only after a validation error identifying a rejected parameter.
    while (request.stream
        || request.temperature.is_some()
        || request.options.is_some()
        || request.format.is_some()
        || request.response_format.is_some())
        && matches!(response.status().as_u16(), 400 | 422)
    {
        let detail = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|body| {
                body.get("error")
                    .or(body.get("detail"))
                    .map(|detail| detail.to_string().to_lowercase())
            })
            .unwrap_or_default();
        let rejects_temperature = detail.contains("temperature")
            && [
                "unsupported",
                "not support",
                "not allowed",
                "only the default",
                "unrecognized",
                "unknown",
                "extra_forbidden",
            ]
            .iter()
            .any(|reason| detail.contains(*reason));
        if (request.response_format.is_some() || request.format.is_some())
            && (detail.contains("response_format")
                || detail.contains("json_object")
                || (request.format.is_some() && detail.contains("format")))
        {
            request.format = None;
            request.response_format = None;
        } else if request.max_tokens.is_some() && detail.contains("max_completion_tokens") {
            request.max_completion_tokens = request.max_tokens.take();
        } else if (request.temperature.is_some()
            || request
                .options
                .as_ref()
                .is_some_and(|options| options.temperature.is_some()))
            && rejects_temperature
        {
            request.temperature = None;
            if let Some(options) = &mut request.options {
                options.temperature = None;
            }
        } else if request.stream_options.is_some()
            && (detail.contains("stream_options") || detail.contains("include_usage"))
        {
            request.stream_options = None;
        } else if request.stream && detail.contains("stream") {
            request.stream = false;
            request.stream_options = None;
        } else {
            return Err(if with_images {
                image_error
            } else {
                "Сервер отклонил параметры запроса к модели."
            }
            .into());
        }
        response = post(&request)?.await.map_err(request_error)?;
    }
    if with_images && matches!(response.status().as_u16(), 400 | 413 | 415 | 422) {
        return Err(image_error.into());
    }
    if response.status().is_success() {
        progress
            .send(Progress::Receiving)
            .map_err(|_| "Окно чата закрыто.")?;
        let mime = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        if mime.eq_ignore_ascii_case("text/event-stream")
            || mime.eq_ignore_ascii_case("application/x-ndjson")
            || mime.eq_ignore_ascii_case("application/ndjson")
        {
            let sse = mime.eq_ignore_ascii_case("text/event-stream");
            return stream::read(response, sse, progress).await;
        }
    }
    let (message, usage) = match connection.provider {
        Provider::Ollama => {
            let reply = read_response::<OllamaChatResponse>(response).await?;
            if reply.done_reason.as_deref() == Some("length") {
                return Err(output_guard::LIMIT.into());
            }
            (
                reply.message,
                Some(TokenUsage {
                    input: reply.prompt_eval_count,
                    output: reply.eval_count,
                }),
            )
        }
        Provider::LlamaCpp | Provider::OpenAi => {
            let reply = read_response::<OpenAiChatResponse>(response).await?;
            let choice = reply
                .choices
                .into_iter()
                .next()
                .ok_or("Сервер не вернул ни одного ответа.")?;
            if choice.finish_reason.as_deref() == Some("length") {
                return Err(output_guard::LIMIT.into());
            }
            (
                choice.message,
                reply.usage.map(|usage| TokenUsage {
                    input: usage.prompt_tokens,
                    output: usage.completion_tokens,
                }),
            )
        }
    };
    if !matches!(message.role, Role::Assistant) || message.content.trim().is_empty() {
        return Err("Сервер вернул пустой или неожиданный ответ.".into());
    }
    output_guard::check(&message.content, 0)?;
    Ok(ModelReply {
        message,
        usage: usage.filter(|counts| counts.input.is_some() || counts.output.is_some()),
    })
}

async fn read_response<T: serde::de::DeserializeOwned>(response: Response) -> Result<T, String> {
    if response.status().is_success() {
        return response.json().await.map_err(request_error);
    }
    let status = response.status();
    Err(match status.as_u16() {
        401 | 403 => "Сервер отклонил запрос. Проверьте ключ API и права доступа.".into(),
        404 => "Сервер вернул HTTP 404. Проверьте тип сервера, базовый адрес и выбранную модель."
            .into(),
        503 => {
            "Сервер модели пока недоступен. Дождитесь загрузки модели и повторите запрос.".into()
        }
        _ => format!("Сервер модели вернул HTTP {}.", status.as_u16()),
    })
}

fn request_error(error: reqwest::Error) -> String {
    if error.is_connect() {
        "Не удалось подключиться к серверу модели. Проверьте адрес и убедитесь, что сервер запущен."
            .into()
    } else if error.is_timeout() {
        "Сервер модели не ответил вовремя. Попробуйте снова.".into()
    } else if error.is_decode() {
        "Сервер вернул ответ в неожиданном формате. Проверьте выбранный тип сервера.".into()
    } else {
        format!(
            "Ошибка подключения к серверу модели: {}",
            error.without_url()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::output_guard;
    #[test]
    fn chat_temperature_uses_the_provider_request_format() {
        use super::{ChatRequest, Provider};

        for provider in [Provider::Ollama, Provider::LlamaCpp, Provider::OpenAi] {
            let request = |temperature| {
                serde_json::to_value(ChatRequest::new(
                    "model".into(),
                    Vec::new(),
                    provider,
                    temperature,
                    false,
                ))
                .unwrap()
            };
            let body = request(Some(0.2));
            if matches!(provider, Provider::Ollama) {
                assert_eq!(body["options"]["temperature"], 0.2);
                assert!(body.get("temperature").is_none());
            } else {
                assert_eq!(body["temperature"], 0.2);
                assert!(body.get("options").is_none());
            }
            let body = request(None);
            assert!(body.get("temperature").is_none());
            assert!(body["options"]["temperature"].is_null());
            if matches!(provider, Provider::Ollama) {
                assert_eq!(body["options"]["num_predict"], output_guard::MAX_TOKENS);
            } else {
                assert_eq!(body["max_tokens"], output_guard::MAX_TOKENS);
            }
            assert!(body.get("format").is_none());
            assert!(body.get("response_format").is_none());
        }
    }

    #[test]
    fn structured_chat_uses_the_provider_json_format() {
        use super::{ChatRequest, Provider};

        for provider in [Provider::Ollama, Provider::LlamaCpp, Provider::OpenAi] {
            let body = serde_json::to_value(ChatRequest::new(
                "model".into(),
                Vec::new(),
                provider,
                None,
                true,
            ))
            .unwrap();
            if matches!(provider, Provider::Ollama) {
                assert_eq!(body["format"], "json");
                assert!(body.get("response_format").is_none());
            } else {
                assert_eq!(body["response_format"]["type"], "json_object");
                assert!(body.get("format").is_none());
            }
        }
    }

    #[test]
    fn server_address_preserves_port_and_proxy_prefix() {
        for (server, expected) in [
            (
                " http://localhost:11438 ",
                "http://localhost:11438/api/chat",
            ),
            (
                "https://models.local/ollama/",
                "https://models.local/ollama/api/chat",
            ),
            ("http://[::1]:11434", "http://[::1]:11434/api/chat"),
        ] {
            assert_eq!(
                super::endpoint(server, super::Provider::Ollama, true)
                    .unwrap()
                    .as_str(),
                expected
            );
        }
    }

    #[test]
    fn server_address_rejects_credentials_and_non_http_urls() {
        for server in [
            "file:///models",
            "http://user:secret@localhost/",
            "http://localhost/?key=secret",
            "http://localhost/#models",
        ] {
            assert!(super::endpoint(server, super::Provider::Ollama, false).is_err());
        }
    }

    #[test]
    fn llama_cpp_accepts_a_base_with_or_without_v1() {
        for base in ["http://localhost:8080", "http://localhost:8080/v1/"] {
            assert_eq!(
                super::endpoint(base, super::Provider::LlamaCpp, false)
                    .unwrap()
                    .as_str(),
                "http://localhost:8080/v1/models"
            );
        }
        assert_eq!(
            super::endpoint(
                "https://models.local/llama/v1",
                super::Provider::LlamaCpp,
                true
            )
            .unwrap()
            .as_str(),
            "https://models.local/llama/v1/chat/completions",
        );
    }

    #[test]
    fn context_endpoints_preserve_prefix_and_select_the_llama_model() {
        let llama = super::context_endpoint(
            "https://models.local/llama/v1/",
            super::Provider::LlamaCpp,
            "owner/model:tag",
        )
        .unwrap()
        .unwrap();
        assert_eq!(llama.path(), "/llama/props");
        assert_eq!(llama.query_pairs().next().unwrap().1, "owner/model:tag");
        let ollama =
            super::context_endpoint("http://localhost:11434", super::Provider::Ollama, "model")
                .unwrap()
                .unwrap();
        assert_eq!(ollama.as_str(), "http://localhost:11434/api/ps");
        assert!(super::context_endpoint(
            "http://localhost:1234/v1",
            super::Provider::OpenAi,
            "model"
        )
        .unwrap()
        .is_none());
    }

    #[test]
    fn local_chat_client_initializes_with_updater_tls() {
        super::ModelClient::new().expect("the local chat client must initialize at startup");
    }
}
