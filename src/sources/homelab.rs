//! The machines and services behind the desk: Docker, Tailscale, servers and local services.
use crate::config;
use crate::state::{self, Container, Docker, Health, Peer, Server, Tailnet, Topic};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// One HTTP request over an open pipe or socket, which is how Docker and Tailscale talk to local programs.
fn talk(mut to: impl Read + Write, host: &str, method: &str, path: &str) -> Option<(u16, String)> {
    to.write_all(format!("{method} {path} HTTP/1.0\r\nHost: {host}\r\nContent-Length: 0\r\n\r\n").as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = to.read_to_end(&mut raw); // the far end closes a pipe, which reads as an error
    let raw = String::from_utf8_lossy(&raw);
    let (head, body) = raw.split_once("\r\n\r\n")?;
    Some((head.split_whitespace().nth(1)?.parse().ok()?, body.to_string()))
}

#[cfg(windows)]
mod reach {
    use super::talk;
    use std::path::Path;
    use std::time::Duration;

    fn ask(pipe: &str, host: &str, method: &str, path: &str) -> Option<(u16, String)> {
        let pipe = (0..5).find_map(|_| {
            std::fs::OpenOptions::new().read(true).write(true).open(pipe).ok().or_else(|| {
                std::thread::sleep(Duration::from_millis(60));
                None
            })
        })?;
        talk(pipe, host, method, path)
    }

    pub fn docker(method: &str, path: &str) -> Option<(u16, String)> {
        ask(r"\\.\pipe\docker_engine", "docker", method, path)
    }

    pub fn has_docker() -> bool {
        Path::new(r"C:\Program Files\Docker\Docker\Docker Desktop.exe").is_file()
    }

    pub fn has_tailscale() -> bool {
        Path::new(r"C:\Program Files\Tailscale\tailscaled.exe").is_file()
    }

    pub fn tailscale() -> Option<String> {
        const PIPE: &str = r"\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled";
        ask(PIPE, "local-tailscaled.sock", "GET", "/localapi/v0/status").map(|(_, body)| body)
    }
}

#[cfg(target_os = "macos")]
mod reach {
    use super::talk;
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    fn ask(socket: &Path, host: &str, method: &str, path: &str) -> Option<(u16, String)> {
        let to = UnixStream::connect(socket).ok()?;
        to.set_read_timeout(Some(Duration::from_secs(20))).ok()?;
        talk(to, host, method, path)
    }

    /// Docker Desktop, OrbStack, Colima, and whatever set up the usual place.
    fn sockets() -> [PathBuf; 4] {
        let home = crate::config::home();
        [
            home.join(".docker/run/docker.sock"),
            home.join(".orbstack/run/docker.sock"),
            home.join(".colima/default/docker.sock"),
            "/var/run/docker.sock".into(),
        ]
    }

    pub fn docker(method: &str, path: &str) -> Option<(u16, String)> {
        sockets().iter().filter(|s| s.exists()).find_map(|s| ask(s, "docker", method, path))
    }

    pub fn has_docker() -> bool {
        Path::new("/Applications/Docker.app").is_dir()
    }

    /// The Mac app answers only through its own command line.
    fn command() -> Option<&'static Path> {
        ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale"]
            .into_iter()
            .map(Path::new)
            .find(|p| p.is_file())
    }

    pub fn has_tailscale() -> bool {
        command().is_some()
    }

    pub fn tailscale() -> Option<String> {
        let own = Path::new("/var/run/tailscaled.socket");
        if own.exists() {
            if let Some((200, body)) = ask(own, "local-tailscaled.sock", "GET", "/localapi/v0/status") {
                return Some(body);
            }
        }
        let out = std::process::Command::new(command()?).args(["status", "--json"]).env("TAILSCALE_BE_CLI", "1").output().ok()?;
        String::from_utf8(out.stdout).ok()
    }
}

fn health(state: &str, status: &str) -> Health {
    match state {
        _ if status.contains("unhealthy") => Health::Bad,
        "restarting" | "dead" => Health::Bad,
        _ if status.contains("health: starting") => Health::Starting,
        "running" => Health::Ok,
        _ => Health::Off,
    }
}

fn docker() -> Docker {
    let installed = reach::has_docker();
    let Some((200, body)) = reach::docker("GET", "/containers/json?all=1") else {
        return Docker { installed, ..Default::default() };
    };
    let mut containers: Vec<Container> = serde_json::from_str::<Vec<Value>>(&body)
        .unwrap_or_default()
        .iter()
        .map(|c| Container {
            id: c["Id"].as_str().unwrap_or("").into(),
            name: c["Names"][0].as_str().unwrap_or("").trim_start_matches('/').into(),
            health: health(c["State"].as_str().unwrap_or(""), c["Status"].as_str().unwrap_or("")),
        })
        .collect();
    containers.sort_by(|a, b| (a.health, &a.name).cmp(&(b.health, &b.name)));
    Docker { installed: true, on: true, containers }
}

/// Restarts a container, or starts one that is stopped, then reads the list again.
pub fn restart(id: String) {
    super::spawn("restart", move || {
        if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            reach::docker("POST", &format!("/containers/{id}/restart"));
        }
        state::put(Topic::Docker, docker(), |s| &mut s.docker);
        state::announce(Topic::Docker); // even when nothing changed, so the button stops saying "Restarting"
    });
}

fn tailnet() -> Tailnet {
    if !reach::has_tailscale() {
        return Tailnet::default();
    }
    let answer = reach::tailscale().and_then(|b| serde_json::from_str::<Value>(&b).ok());
    let Some(v) = answer else { return Tailnet { installed: true, ..Default::default() } };
    let mut peers: Vec<Peer> = v["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        // Tailscale's own Funnel relays are listed as peers too. They have no operating system.
        .filter(|p| !p["OS"].as_str().unwrap_or("").is_empty())
        .map(|p| Peer { name: p["DNSName"].as_str().unwrap_or("").split('.').next().unwrap_or("").into(), online: p["Online"] == true })
        .collect();
    peers.sort_by(|a, b| (!a.online, &a.name).cmp(&(!b.online, &b.name)));
    Tailnet { installed: true, on: v["BackendState"] == "Running", ip: v["Self"]["TailscaleIPs"][0].as_str().unwrap_or("").into(), peers }
}

fn dial(host: &str, port: u16, limit: Duration) -> Option<u64> {
    let address = (host, port).to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let started = Instant::now();
    TcpStream::connect_timeout(&address, limit).ok()?;
    Some(started.elapsed().as_millis() as u64)
}

fn servers(misses: &mut HashMap<String, u32>) -> Vec<Server> {
    config::get()
        .servers
        .into_iter()
        .map(|s| {
            let ms = dial(&s.host, s.port, Duration::from_secs(3));
            let missed = misses.entry(format!("{}:{}", s.host, s.port)).or_default();
            *missed = if ms.is_some() { 0 } else { *missed + 1 };
            // One missed answer is noise. Two in a row means it is down.
            let up = if ms.is_some() {
                Some(true)
            } else if *missed >= 2 {
                Some(false)
            } else {
                None
            };
            Server { name: s.name, url: s.url, ms, up }
        })
        .collect()
}

static ASKED: (Mutex<u32>, Condvar) = (Mutex::new(0), Condvar::new());

/// Has both threads look again now, because the settings they go by are new.
pub fn look_again() {
    *ASKED.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    ASKED.1.notify_all();
}

/// Sleeps, unless someone asks for another look since `seen`.
fn rest(seen: &mut u32, long: Duration) {
    let asked = ASKED.0.lock().unwrap_or_else(|e| e.into_inner());
    let waited = ASKED.1.wait_timeout_while(asked, long, |n| *n == *seen);
    *seen = *waited.unwrap_or_else(|e| e.into_inner()).0;
}

pub fn watch() {
    super::spawn("local services", || {
        let mut seen = 0;
        loop {
            state::put(Topic::Docker, docker(), |s| &mut s.docker);
            let up = config::get().services.iter().map(|s| dial("127.0.0.1", s.port, Duration::from_millis(250)).is_some()).collect();
            state::put(Topic::Services, up, |s| &mut s.services);
            rest(&mut seen, Duration::from_secs(5));
        }
    });
    super::spawn("servers", || {
        let mut misses = HashMap::new();
        let (mut round, mut seen) = (0u32, 0);
        loop {
            state::put(Topic::Remote, servers(&mut misses), |s| &mut s.servers);
            // On a Mac this starts a program, so it is asked less often.
            if cfg!(windows) || round % 5 == 0 {
                state::put(Topic::Remote, tailnet(), |s| &mut s.tailnet);
            }
            round = round.wrapping_add(1);
            rest(&mut seen, Duration::from_secs(12));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_health() {
        assert_eq!(health("running", "Up 3 hours (healthy)"), Health::Ok);
        assert_eq!(health("running", "Up 3 hours (unhealthy)"), Health::Bad);
        assert_eq!(health("running", "Up 3 seconds (health: starting)"), Health::Starting);
        assert_eq!(health("restarting", "Restarting (1)"), Health::Bad);
        assert_eq!(health("exited", "Exited (0)"), Health::Off);
    }

    /// `cargo test tailnet_answers -- --ignored --nocapture`
    #[test]
    #[ignore = "needs Tailscale"]
    fn tailnet_answers() {
        let t = tailnet();
        println!("on {} with {} peers, docker on {}", t.on, t.peers.len(), docker().on);
        assert!(t.on);
    }
}
