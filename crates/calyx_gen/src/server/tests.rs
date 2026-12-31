use super::*;
use std::io::{BufRead, BufReader, Read};
use std::time::Instant;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("calyx_gen {name} {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn lock(folder: &Path) -> GpuLock {
    struct Free;
    impl crate::gpu::GpuProbe for Free {
        fn free_mib(&self) -> Result<u64, String> {
            Ok(8000)
        }
        fn total_mib(&self) -> Result<u64, String> {
            Ok(8192)
        }
        fn programs(&self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
    }
    let gpu = crate::gpu::Gpu {
        probe: Box::new(Free),
        lock_file: folder.join("gpu.lock"),
        poll: Duration::from_millis(1),
    };
    gpu.reserve(0, &mut Vec::new()).unwrap()
}

/// Runs one of the ignored functions below as a program of its own.
fn program(name: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", &format!("server::tests::{name}")])
        // What follows `--` is taken as more names of tests.
        .args(["--ignored", "--nocapture", "--"]);
    command
}

fn answers(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Not a test of its own: a server that sends back what it is sent, and
/// refuses `/bad`.
#[test]
#[ignore = "runs until the test that starts it stops it"]
fn an_echo_server() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.last().unwrap().parse().unwrap();
    assert!(args.contains(&"127.0.0.1".to_string()));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    eprintln!("the echo server listens");
    for stream in listener.incoming() {
        let mut stream = stream.unwrap();
        let mut input = BufReader::new(stream.try_clone().unwrap());
        let (mut first, mut line, mut length) = (String::new(), String::new(), 0);
        // The check whether it answers connects and sends nothing.
        if input.read_line(&mut first).unwrap_or(0) == 0 {
            continue;
        }
        while input.read_line(&mut line).unwrap() > 2 {
            if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            line.clear();
        }
        let mut body = vec![0; length];
        input.read_exact(&mut body).unwrap();
        let status = if first.contains("/bad") { 400 } else { 200 };
        write!(
            stream,
            "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        stream.write_all(&body).unwrap();
    }
}

#[test]
fn a_server_answers_until_it_is_dropped() {
    let folder = folder("server");
    let lock = lock(&folder);
    let log = folder.join("log.txt");
    let mut server = Server::start("echo", program("an_echo_server"), &log, &lock).unwrap();
    assert_eq!(
        server.request("/a", Some("{\"b\":1}")).unwrap(),
        b"{\"b\":1}"
    );
    let err = server.request("/bad", Some("no such sound")).unwrap_err();
    for text in [
        "echo failed at /bad",
        "no such sound",
        "the echo server listens",
    ] {
        assert!(err.contains(text), "{text} is not in: {err}");
    }
    let port = server.port;
    assert!(answers(port));
    drop(server);
    assert!(!answers(port));
}

#[test]
fn a_server_that_does_not_start_says_why() {
    let folder = folder("no server");
    let lock = lock(&folder);
    let log = folder.join("log.txt");
    let started = Server::start("moss", program("no_such_program"), &log, &lock);
    let err = started.err().unwrap();
    // The test program runs no tests and ends.
    assert!(err.contains("moss did not start (it ended with"), "{err}");
    assert!(err.contains("0 passed"), "{err}");
}

/// Not a test of its own: stands for a `calyx_gen` that is killed during a job.
#[test]
#[ignore = "runs until the test that starts it stops it"]
fn a_program_with_a_server() {
    let folder = PathBuf::from(std::env::var_os("CALYX_GEN_TEST_FOLDER").unwrap());
    let lock = lock(&folder);
    let log = folder.join("log.txt");
    let server = Server::start("echo", program("an_echo_server"), &log, &lock).unwrap();
    std::fs::write(folder.join("port"), server.port.to_string()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn a_server_ends_with_a_killed_program() {
    let folder = folder("killed");
    let mut running = program("a_program_with_a_server")
        .env("CALYX_GEN_TEST_FOLDER", &folder)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut port = None;
    wait_until("the server did not start", || {
        let text = std::fs::read_to_string(folder.join("port"));
        port = text.ok().and_then(|text| text.parse().ok());
        port.is_some()
    });
    assert!(answers(port.unwrap()));
    running.kill().unwrap();
    running.wait().unwrap();
    wait_until("the server outlived the program", || {
        !answers(port.unwrap())
    });
}
