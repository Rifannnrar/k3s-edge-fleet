use serde::Serialize;
use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Clone)]
struct TelemetryPayload {
    drone_id: String,
    pod_name: String,
    pod_ip: String,
    node_name: String,
    arch: String,
    app_version: String,
    flight_mode: String,
    x: f32,
    y: f32,
    tx: f32,
    ty: f32,
    speed_kmh: f32,
    battery: f32,
    seq: u64,
    ts_ms: u64,
}

struct SimpleRng(u64);

impl SimpleRng {
    fn new(seed_str: &str) -> Self {
        let mut h: u64 = 14695981039346656037;
        for b in seed_str.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        Self((h ^ now) | 1)
    }

    fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + self.next_f32() * (max - min)
    }
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn parse_http_url(url: &str) -> (String, String) {
    let trimmed = url.strip_prefix("http://").unwrap_or(url);
    match trimmed.find('/') {
        Some(idx) => (trimmed[..idx].to_string(), trimmed[idx..].to_string()),
        None => (trimmed.to_string(), "/".to_string()),
    }
}

fn post_json(host_port: &str, path: &str, body: &str) -> Result<(), String> {
    let addr = host_port
        .to_socket_addrs()
        .map_err(|e| format!("DNS/Addr err: {}", e))?
        .next()
        .ok_or_else(|| "Alamat tidak ditemukan".to_string())?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("Connect err: {}", e))?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));

    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        path, host_port, body.len(), body
    );
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut resp = [0u8; 64];
    let _ = stream.read(&mut resp);
    Ok(())
}

fn http_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

fn start_chaos_server() {
    thread::spawn(|| {
        let listener = match TcpListener::bind("0.0.0.0:8081") {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[drone-controller] Gagal bind port 8081: {}", e);
                return;
            }
        };
        println!("[drone-controller] Chaos & Health server aktif di :8081");

        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 512];
            if let Ok(n) = stream.read(&mut buf) {
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.starts_with("POST /chaos/crash") {
                    let resp = http_response("{\"crashing\":true}");
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    eprintln!("[CHAOS] Perintah crash diterima! Menghentikan proses dengan exit(1)...");
                    thread::sleep(Duration::from_millis(100));
                    std::process::exit(1);
                } else {
                    let resp = http_response("{\"status\":\"ok\"}");
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        }
    });
}

fn main() {
    let hub_url = env::var("HUB_URL")
        .unwrap_or_else(|_| "http://fleet-hub.edge-fleet.svc.cluster.local:8080/api/telemetry".to_string());
    let (host_port, path) = parse_http_url(&hub_url);

    let pod_name = env::var("POD_NAME").unwrap_or_else(|_| "drone-local-01".to_string());
    let pod_ip = env::var("POD_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
    let node_name = env::var("NODE_NAME").unwrap_or_else(|_| "local-node".to_string());
    let app_version = env::var("APP_VERSION").unwrap_or_else(|_| "v1".to_string());
    let flight_mode = env::var("FLIGHT_MODE").unwrap_or_else(|_| "ECO".to_string());
    let tick_ms: u64 = env::var("TICK_MS")
        .unwrap_or_else(|_| "700".to_string())
        .parse()
        .unwrap_or(700);

    let arch = env::consts::ARCH.to_string();
    let short_id = if pod_name.len() > 5 {
        &pod_name[pod_name.len() - 5..]
    } else {
        &pod_name
    };
    let drone_id = format!("DRN-{}", short_id.to_uppercase());

    println!(
        "[drone-controller] Start | drone={} pod={} node={} ({}) ver={} mode={} hub={}",
        drone_id, pod_name, node_name, arch, app_version, flight_mode, hub_url
    );

    start_chaos_server();

    let mut rng = SimpleRng::new(&pod_name);
    let mut x = rng.range(60.0, 740.0);
    let mut y = rng.range(60.0, 390.0);
    let mut tx = rng.range(60.0, 740.0);
    let mut ty = rng.range(60.0, 390.0);
    let mut battery = rng.range(65.0, 99.0);
    let mut seq: u64 = 0;

    let base_speed = if flight_mode.eq_ignore_ascii_case("TURBO") || app_version == "v2" {
        32.0f32
    } else {
        16.0f32
    };

    loop {
        let dx = tx - x;
        let dy = ty - y;
        let dist = (dx * dx + dy * dy).sqrt();

        if dist < 20.0 {
            tx = rng.range(50.0, 750.0);
            ty = rng.range(50.0, 400.0);
        } else {
            let step = base_speed * 0.8;
            x += (dx / dist) * step;
            y += (dy / dist) * step;
        }

        battery -= 0.08;
        if battery < 20.0 {
            battery = 99.0;
        }

        seq += 1;
        let payload = TelemetryPayload {
            drone_id: drone_id.clone(),
            pod_name: pod_name.clone(),
            pod_ip: pod_ip.clone(),
            node_name: node_name.clone(),
            arch: arch.clone(),
            app_version: app_version.clone(),
            flight_mode: flight_mode.clone(),
            x: (x * 10.0).round() / 10.0,
            y: (y * 10.0).round() / 10.0,
            tx: (tx * 10.0).round() / 10.0,
            ty: (ty * 10.0).round() / 10.0,
            speed_kmh: base_speed + rng.range(-1.5, 1.5),
            battery: (battery * 10.0).round() / 10.0,
            seq,
            ts_ms: epoch_ms(),
        };

        if let Ok(json_str) = serde_json::to_string(&payload) {
            if let Err(e) = post_json(&host_port, &path, &json_str) {
                eprintln!("[drone-controller] Gagal kirim ke {}: {}", hub_url, e);
            }
        }

        thread::sleep(Duration::from_millis(tick_ms));
    }
}
