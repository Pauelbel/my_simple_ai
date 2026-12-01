use super::{output_guard, request_error, Message, ModelReply, Role, TokenUsage};
use reqwest::Response;
use serde::Serialize;
use serde_json::Value;
use tauri::ipc::Channel;

#[derive(Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "camelCase")]
pub enum Progress {
    Waiting,
    Receiving,
    Activity,
    Delta(String),
}

#[derive(Default)]
struct Answer {
    text: String,
    reasoning: String,
    usage: Option<TokenUsage>,
    finished: bool,
}

const INVALID: &str = "Сервер вернул повреждённый поток ответа.";
const MAX_FRAME: usize = 8 * 1024 * 1024;

impl Answer {
    fn frame(
        &mut self,
        data: &str,
        sse: bool,
        emit: &mut impl FnMut(Progress) -> Result<(), String>,
    ) -> Result<bool, String> {
        if sse && data.trim() == "[DONE]" {
            return Ok(true);
        }
        let event: Value = serde_json::from_str(data).map_err(|_| INVALID)?;
        if event.get("error").is_some_and(|error| !error.is_null()) {
            return Err("Сервер сообщил об ошибке во время генерации.".into());
        }
        let (message, counts, done) = if sse {
            let choice = event["choices"].as_array().and_then(|choices| {
                choices
                    .iter()
                    .find(|choice| choice["index"].as_u64().unwrap_or(0) == 0)
            });
            if choice.is_some_and(|value| value["finish_reason"] == "length") {
                return Err(output_guard::LIMIT.into());
            }
            self.finished |= choice.is_some_and(|value| value["finish_reason"].is_string());
            (
                choice.map(|value| &value["delta"]),
                (
                    &event["usage"]["prompt_tokens"],
                    &event["usage"]["completion_tokens"],
                ),
                false,
            )
        } else {
            if event["done_reason"] == "length" {
                return Err(output_guard::LIMIT.into());
            }
            (
                event.get("message"),
                (&event["prompt_eval_count"], &event["eval_count"]),
                event["done"].as_bool() == Some(true),
            )
        };
        if let Some(reasoning) = message.and_then(|value| {
            value["reasoning_content"]
                .as_str()
                .or_else(|| value["thinking"].as_str())
        }) {
            let start = self.reasoning.len();
            self.reasoning.push_str(reasoning);
            output_guard::check(&self.reasoning, start)?;
        }
        if let Some(text) = message
            .and_then(|v| v["content"].as_str())
            .filter(|s| !s.is_empty())
        {
            let start = self.text.len();
            self.text.push_str(text);
            output_guard::check(&self.text, start)?;
            emit(Progress::Delta(text.to_owned()))?;
        } else if message.is_some() {
            // A provider can signal activity before emitting public answer text.
            emit(Progress::Activity)?;
        }
        let count = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let usage = TokenUsage {
            input: count(counts.0),
            output: count(counts.1),
        };
        if usage.input.is_some() || usage.output.is_some() {
            self.usage = Some(usage);
        }
        Ok(done)
    }
}

#[derive(Default)]
struct Frames {
    line: Vec<u8>,
    data: String,
    answer: Answer,
}

impl Frames {
    fn line(
        &mut self,
        sse: bool,
        emit: &mut impl FnMut(Progress) -> Result<(), String>,
    ) -> Result<bool, String> {
        let line = std::str::from_utf8(&self.line)
            .map_err(|_| INVALID)?
            .trim_end_matches('\r');
        let done = if sse {
            if line.is_empty() && !self.data.is_empty() {
                let done = self
                    .answer
                    .frame(self.data.trim_end_matches('\n'), true, emit)?;
                self.data.clear();
                done
            } else {
                if let Some(data) = line.strip_prefix("data:") {
                    self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                    self.data.push('\n');
                    if self.data.len() > MAX_FRAME {
                        return Err(INVALID.into());
                    }
                }
                false
            }
        } else if line.trim().is_empty() {
            false
        } else {
            self.answer.frame(line, false, emit)?
        };
        self.line.clear();
        Ok(done)
    }

    fn push(
        &mut self,
        bytes: &[u8],
        sse: bool,
        emit: &mut impl FnMut(Progress) -> Result<(), String>,
    ) -> Result<bool, String> {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            let complete = part.last() == Some(&b'\n');
            let payload = if complete {
                &part[..part.len() - 1]
            } else {
                part
            };
            if self.line.len() + payload.len() > MAX_FRAME {
                return Err(INVALID.into());
            }
            self.line.extend_from_slice(payload);
            if complete && self.line(sse, emit)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(super) async fn read(
    mut response: Response,
    sse: bool,
    progress: &Channel<Progress>,
) -> Result<ModelReply, String> {
    let mut frames = Frames::default();
    let mut emit = |event| {
        progress
            .send(event)
            .map_err(|_| "Окно чата закрыто.".to_string())
    };
    loop {
        match response.chunk().await.map_err(request_error)? {
            Some(bytes) => {
                if frames.push(&bytes, sse, &mut emit)? {
                    break;
                }
            }
            None => {
                if !frames.push(b"\n\n", sse, &mut emit)? && !frames.answer.finished {
                    return Err("Соединение прервалось до завершения ответа.".into());
                }
                break;
            }
        }
    }
    if frames.answer.text.trim().is_empty() {
        return Err("Сервер завершил запрос без текста ответа.".into());
    }
    Ok(ModelReply {
        message: Message {
            role: Role::Assistant,
            content: frames.answer.text,
        },
        usage: frames.answer.usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_repeated_reasoning_without_sending_it_to_the_ui() {
        let mut frames = Frames::default();
        let repeated = serde_json::json!({
            "choices": [{"delta": {"reasoning_content": "Повторяющийся вывод.\n".repeat(4)}}]
        });
        let result = frames.push(
            format!("data: {repeated}\n\n").as_bytes(),
            true,
            &mut |_| {
                panic!("The repeating delta must not reach the UI");
            },
        );
        assert_eq!(result, Err(output_guard::LOOP.into()));
    }

    #[test]
    fn sse_handles_fragmented_utf8_and_keeps_only_public_text() {
        let input = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"internal\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"Ответ\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n";
        let mut frames = Frames::default();
        let mut received = String::new();
        let mut done = false;
        for byte in input.as_bytes().chunks(1) {
            done = frames
                .push(byte, true, &mut |event| {
                    if let Progress::Delta(text) = event {
                        received.push_str(&text);
                    }
                    Ok(())
                })
                .unwrap();
        }
        assert!(done);
        assert_eq!(received, "Ответ");
        assert_eq!(frames.answer.text, received);
    }

    #[test]
    fn ollama_uses_final_counts_and_done_flag() {
        let mut frames = Frames::default();
        let input = b"{\"message\":{\"content\":\"ok\"},\"done\":false}\n{\"done\":true,\"eval_count\":2}\n";
        assert!(frames.push(input, false, &mut |_| Ok(())).unwrap());
        assert_eq!(frames.answer.text, "ok");
        assert_eq!(frames.answer.usage.unwrap().output, Some(2));
    }
}
