use super::*;

#[test]
fn chat_images_and_existing_thumbnails_use_the_original_storage_layout() {
    let temp = tempfile::tempdir().unwrap();
    let png = b"\x89PNG\r\n\x1a\n";
    let webp = b"RIFF1234WEBP";
    let id = store(temp.path(), &STANDARD.encode(png), &STANDARD.encode(webp)).unwrap();
    assert_eq!(id.len(), 32);
    assert_eq!(read_image(temp.path(), &id, false).unwrap(), png);
    assert_eq!(read_image(temp.path(), &id, true).unwrap(), webp);
    let previous = "a".repeat(32);
    fs::write(temp.path().join(format!("{previous}.thumb")), webp).unwrap();
    assert_eq!(read_image(temp.path(), &previous, true).unwrap(), webp);
}

#[test]
fn invalid_or_oversized_attachments_do_not_create_files() {
    let temp = tempfile::tempdir().unwrap();
    let image = STANDARD.encode(b"\xff\xd8\xff");
    for bad in [
        "not base64",
        "YQ==",
        &STANDARD.encode(vec![1; MAX_PREVIEW + 1]),
    ] {
        assert!(store(temp.path(), &image, bad).is_err());
    }
    assert!(store(temp.path(), "YQ==", &image).is_err());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    for id in ["../notes", "", "0123", &"A".repeat(32), &".".repeat(32)] {
        assert!(read_image(temp.path(), id, false).is_err());
    }
}
