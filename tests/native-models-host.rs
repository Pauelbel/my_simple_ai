use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

fn fixture() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let descriptor = br#"{"apiVersion":1,"id":"models","version":"0.1.0","settingsTab":{"label":"Models","description":"Local model"},"capabilities":["models.local"]}"#.to_vec();
    let payload = serde_json::to_vec(&serde_json::json!({
        "schemaVersion": 2, "plugins": [{"id":"models","version":"0.1.0","sha256":hex_digest(&descriptor)}],
    })).unwrap();
    let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
    let sig = key.sign(&[SIGNING_CONTEXT, payload.as_slice()].concat());
    let envelope = serde_json::to_vec(&serde_json::json!({
        "payload": STANDARD.encode(payload), "signature": STANDARD.encode(sig.as_ref())
    }))
    .unwrap();
    (key.public_key().as_ref().to_vec(), envelope, descriptor)
}

#[test]
fn signed_descriptor_does_not_activate_when_altered_or_signed_by_another_key() {
    let (key, envelope, mut descriptor) = fixture();
    let installed = verify_package(&key, &envelope, &descriptor).unwrap();
    assert_eq!(installed.version, "0.1.0");
    assert!(verify_package(&[0; 32], &envelope, &descriptor).is_err());
    descriptor.push(b' ');
    assert!(verify_package(&key, &envelope, &descriptor).is_err());
}

#[test]
fn installation_survives_restart_but_disabled_and_tampered_state_cannot_connect() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("models.package.json");
    let (key, envelope, descriptor) = fixture();
    assert!(load_install(&file, &key).unwrap().is_none());
    let mut invalid = descriptor.clone();
    invalid.push(b' ');
    assert!(commit_install(&file, &key, &envelope, &invalid).is_err());
    assert!(!file.exists());
    let info = commit_install(&file, &key, &envelope, &descriptor).unwrap();
    assert_eq!(info.version, "0.1.0");
    assert!(require_enabled(&file, &key).is_ok());
    let original = fs::read(&file).unwrap();
    assert!(commit_install(&file, &key, &envelope, &invalid).is_err());
    assert!(commit_install(&file, &key, &envelope, &descriptor).is_err());
    assert_eq!(fs::read(&file).unwrap(), original);
    let mut state: StoredPackage = serde_json::from_slice(&original).unwrap();
    state.enabled = false;
    crate::write_app_json(&file, &state).unwrap();
    assert!(require_enabled(&file, &key).is_err());
    state.enabled = true;
    state.package = STANDARD.encode("tampered");
    crate::write_app_json(&file, &state).unwrap();
    assert!(require_enabled(&file, &key).is_err());
}

#[test]
fn loopback_only_no_ipv4_shorthand_paths_credentials_invalid_port_or_other_schemes() {
    assert_eq!(
        normalize_endpoint("http://localhost:11434/v1/").unwrap(),
        "http://127.0.0.1:11434/v1"
    );
    assert_eq!(
        normalize_endpoint("http://127.0.0.1").unwrap(),
        "http://127.0.0.1/v1"
    );
    for url in [
        "https://127.0.0.1",
        "http://127.1",
        "http://127.0.0.1:0",
        "http://127.0.0.1:65536",
        "http://evil.example",
        "http://localhost@evil.example/v1",
        "http://user:pw@localhost",
        "http://localhost/foo",
        "http://localhost/v1?a=1",
    ] {
        assert!(normalize_endpoint(url).is_err(), "{url}");
    }
}

#[test]
fn chat_payload_is_bounded_and_only_forwards_dialogue_text() {
    let message = |role: &str, content: &str| ChatMessage {
        role: role.to_owned(),
        content: content.to_owned(),
    };
    let valid = [message("system", "Стиль"), message("user", "Привет!")];
    assert!(check_messages(&valid).is_ok());
    assert!(check_messages(&[]).is_err());
    assert!(check_messages(&[message("assistant", "Ответ")]).is_err());
    assert!(check_messages(&[message("tool", "command"), message("user", "go")]).is_err());
    assert!(check_messages(&[message("user", &"ю".repeat(96001))]).is_err());
    assert!(
        serde_json::from_str::<ChatMessage>(r#"{"role":"user","content":"Hi","tools":[]}"#)
            .is_err()
    );
}

#[test]
#[ignore = "read-only smoke against a public GitHub tag; opt in"]
fn live_tag_download_uses_native_transport() {
    let url = "https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags/v1.0.0/plugins/catalog.json";
    let bytes = tauri::async_runtime::block_on(download(url)).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["schemaVersion"], 1);
}

#[test]
fn native_loopback_probes_only_fixed_routes_and_recovers_from_http_502() {
    use std::{io::Write, net::TcpListener, thread};
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", server.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for (route, status, body) in [
            (
                "GET /v1/models ",
                "200 OK",
                r#"{"data":[{"id":"fixture"},{"id":"fixture"}]}"#,
            ),
            ("POST /v1/chat/completions ", "502 Bad Gateway", "{}"),
            (
                "POST /v1/chat/completions ",
                "200 OK",
                r#"{"choices":[{"finish_reason":"length","message":{"content":""}}]}"#,
            ),
            (
                "POST /v1/chat/completions ",
                "200 OK",
                r#"{"choices":[{"message":{"content":"Готово"}}]}"#,
            ),
        ] {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = [0; 4096];
            let size = client.read(&mut request).unwrap();
            assert!(String::from_utf8_lossy(&request[..size]).starts_with(route));
            write!(
                client,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    tauri::async_runtime::block_on(async {
        assert!(
            matches!(model_request(ModelAction::List, &origin, None).await.unwrap(), ModelReply::List(names) if names == ["fixture"])
        );
        assert!(model_request(ModelAction::Probe, &origin, Some("fixture"))
            .await
            .err()
            .unwrap()
            .contains("502"));
        assert!(
            matches!(model_request(ModelAction::Probe, &origin, Some("fixture")).await.unwrap(), ModelReply::Probe(reply) if reply == "Готово")
        );
    });
    worker.join().unwrap();
}
