use super::*;
use std::io::Write;
use std::net::TcpListener;

#[test]
fn call_matches_response_ids_and_ignores_others() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let request: RequestEnvelope = serde_json::from_str(line.trim()).unwrap();
        // Send an unrelated response first, then the real one.
        let noise = ResponseEnvelope::ok(9999, serde_json::json!("noise"));
        let real = ResponseEnvelope::ok(request.id, serde_json::json!({ "pong": true }));
        for response in [noise, real] {
            let mut out = serde_json::to_string(&response).unwrap();
            out.push('\n');
            stream.write_all(out.as_bytes()).unwrap();
        }
    });

    let mut client = Client::connect(port, Duration::from_secs(5)).unwrap();
    let payload = client
        .call(Command::Ping, Duration::from_secs(5))
        .expect("call should succeed");
    match payload {
        ResponsePayload::Ok { data } => assert_eq!(data, serde_json::json!({ "pong": true })),
        ResponsePayload::Error { .. } => panic!("expected ok"),
    }
    server.join().unwrap();
}

#[test]
fn the_hosts_of_one_project_are_found_apart() {
    let dir = std::env::temp_dir().join(format!("calyx-ctl-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".calyx")).unwrap();
    for (host, info) in [
        (RemoteHost::Editor, r#"{"port":4655,"pid":7}"#),
        (RemoteHost::Player, r#"{"port":4656,"pid":8}"#),
        (RemoteHost::HeadlessEditor, r#"{"port":4657,"pid":9}"#),
    ] {
        std::fs::write(host.discovery_path(&dir), info).unwrap();
    }

    let editor = discover(RemoteHost::Editor, &dir).unwrap();
    let player = discover(RemoteHost::Player, &dir).unwrap();
    let headless = discover(RemoteHost::HeadlessEditor, &dir).unwrap();
    assert_eq!((editor.port, editor.pid), (4655, 7));
    assert_eq!((player.port, player.pid), (4656, 8));
    assert_eq!((headless.port, headless.pid), (4657, 9));

    // A host that does not run is named, never replaced by another one.
    for (host, asked) in [
        (RemoteHost::Player, "is the player running"),
        (RemoteHost::HeadlessEditor, "is the headless editor running"),
        (RemoteHost::Editor, "is the editor running"),
    ] {
        std::fs::remove_file(host.discovery_path(&dir)).unwrap();
        let error = discover(host, &dir).unwrap_err().to_string();
        assert!(error.contains(asked), "{error}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
