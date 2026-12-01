pub(super) const LOOP: &str = "Модель повторяет один и тот же фрагмент.";
pub(super) const LIMIT: &str = "Достигнут лимит генерации.";
const MAX_BYTES: usize = 64 * 1024;
pub(super) const MAX_TOKENS: u32 = 4096;

pub(super) fn check(text: &str, previous_len: usize) -> Result<(), String> {
    if text.len() > MAX_BYTES {
        return Err(LIMIT.into());
    }
    let bytes = text.as_bytes();
    // A proxy can batch a whole answer, including ordinary text after the loop.
    for end in (previous_len + 1).max(48)..=text.len() {
        for width in 16..=512.min(end / 3) {
            if bytes[end - 1] != bytes[end - width - 1]
                || bytes[end - 1] != bytes[end - width * 2 - 1]
            {
                continue;
            }
            let first = &bytes[end - width * 3..end - width * 2];
            if first == &bytes[end - width * 2..end - width]
                && first == &bytes[end - width..end]
                && first
                    .iter()
                    .any(|byte| byte.is_ascii_alphanumeric() || !byte.is_ascii())
            {
                return Err(LOOP.into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_markdown_loops_inside_a_batched_delta() {
        let block = "### Результат\nПроверка завершена.\n\n";
        assert!(check(&format!("{block}{block}"), 0).is_ok());
        assert_eq!(
            check(
                &format!("Вводная.\n{block}{block}{block}Дальше обычный текст."),
                0
            ),
            Err(LOOP.into())
        );
    }

    #[test]
    fn bounds_output_even_without_repetition() {
        assert_eq!(check(&"a".repeat(MAX_BYTES + 1), 0), Err(LIMIT.into()));
    }
}
