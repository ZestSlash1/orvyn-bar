//! The machines and services behind the desk: Docker, Tailscale, servers and local services.
use crate::config;
use crate::state::{self, Container, Docker, Health, Peer, Server, Tailnet, Topic};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};

/// One HTTP request over a Windows named pipe, which is how Docker and Tailscale talk to local programs.
fn ask(pipe: &str, host: &str, method: &str, path: &str) -> Option<(u16, String)> {
    let mut pipe = (0..5).find_map(|_| {
        OpenOptions::new().read(true).write(true).open(pipe).ok().or_else(|| {
            std::thread::sleep(Duration::from_millis(60));
            None
        })
    })?;
    pipe.write_all(format!("{method} {path} HTTP/1.0\r\nHost: {host}\r\nContent-Length: 0\r\n\r\n").as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = pipe.read_to_end(&mut raw); // the far end closes the pipe, which reads as an error
    let raw = String::from_utf8_lossy(&raw);
    let (head, body) = raw.split_once("\r\n\r\n")?;
    Some((head.split_whitespace().nth(1)?.parse().ok()?, body.to_string()))
}

fn docker_ask(method: &str, path: &str) -> Option<(u16, String)> {
    ask(r"\\.\pipe\docker_engine", "docker", method, path)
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
    let installed = Path::new(r"C:\Program Files\Docker\Docker\Docker Desktop.exe").is_file();
    let Some((200, body)) = docker_ask("GET", "/containers/json?all=1") else {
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
            docker_ask("POST", &format!("/containers/{id}/restart"));
        }
        state::put(Topic::Docker, docker(), |s| &mut s.docker);
        state::announce(Topic::Docker); // even when nothing changed, so the button stops saying "Restarting"
    });
}

fn tailnet() -> Tailnet {
    const PIPE: &str = r"\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled";
    if !Path::new(r"C:\Program Files\Tailscale\tailscaled.exe").is_file() {
        return Tailnet::default();
    }
    let answer = ask(PIPE, "local-tailscaled.sock", "GET", "/localapi/v0/status").and_then(|(_, b)| serde_json::from_str::<Value>(&b).ok());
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

fn reach(host: &str, port: u16, limit: Duration) -> Option<u64> {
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
            let ms = reach(&s.host, s.port, Duration::from_secs(3));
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

pub fn watch() {
    super::spawn("local services", || loop {
        state::put(Topic::Docker, docker(), |s| &mut s.docker);
        let up = config::get().services.iter().map(|s| reach("127.0.0.1", s.port, Duration::from_millis(250)).is_some()).collect();
        state::put(Topic::Services, up, |s| &mut s.services);
        std::thread::sleep(Duration::from_secs(5));
    });
    super::spawn("servers", || {
        let mut misses = HashMap::new();
        loop {
            state::put(Topic::Remote, servers(&mut misses), |s| &mut s.servers);
            state::put(Topic::Remote, tailnet(), |s| &mut s.tailnet);
            std::thread::sleep(Duration::from_secs(12));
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
