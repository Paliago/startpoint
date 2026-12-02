#[path = "../src/platform.rs"]
mod platform;
#[path = "../src/storage.rs"]
mod storage;

use startpoint_sdk::{ApplicationPaths, ExecutableLaunch, LaunchTarget};
use std::{
    io::Read,
    net::{TcpListener, TcpStream},
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

fn library_open() {
    let temp = tempfile::tempdir().unwrap();
    let paths = ApplicationPaths {
        data_directory: temp.path().join("data"),
        cache_directory: temp.path().join("cache"),
    };
    drop(storage::Store::open(&paths).unwrap());
    let writer = rusqlite::Connection::open(paths.data_directory.join("library.sqlite3")).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (release, released) = mpsc::channel::<()>();
    let (ready, started) = mpsc::channel();
    let holder = std::thread::spawn(move || {
        ready.send(()).unwrap();
        let _ = released.recv_timeout(Duration::from_millis(350));
        writer.execute_batch("ROLLBACK").unwrap();
    });
    started.recv().unwrap();
    let start = Instant::now();
    let store = storage::Store::open(&paths).unwrap();
    println!("strobe:metric open_us={}", start.elapsed().as_micros());
    drop(release);
    holder.join().unwrap();
    assert!(store.games().unwrap().is_empty());
}

fn resources() -> (i64, i64) {
    let query = format!(
        "$p=Get-Process -Id {}; $p.Threads.Count; $p.HandleCount",
        std::process::id()
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &query])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let mut values = text.lines().map(|line| line.trim().parse().unwrap());
    (values.next().unwrap(), values.next().unwrap())
}

fn launch_games() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let before = resources();
    let mut children = Vec::new();
    for _ in 0..8 {
        platform::launch(
            LaunchTarget::Executable(ExecutableLaunch {
                executable: std::env::current_exe().unwrap(),
                working_directory: None,
                arguments: vec!["child".into(), address.clone()],
            }),
            &[],
        )
        .unwrap();
        children.push(listener.accept().unwrap().0);
    }
    let after = resources();
    println!("strobe:metric threads={}", after.0 - before.0);
    // Both samples include the listener. Only the second includes the eight sockets.
    println!("strobe:metric handles={}", after.1 - before.1 - 8);
    for mut child in children {
        child.shutdown(std::net::Shutdown::Write).unwrap();
        child.read_to_end(&mut Vec::new()).unwrap();
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("library") => library_open(),
        Some("games") => launch_games(),
        Some("child") => {
            let mut socket = TcpStream::connect(std::env::args().nth(2).unwrap()).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            socket.read_to_end(&mut Vec::new()).unwrap();
        }
        _ => panic!("expected library or games"),
    }
}
