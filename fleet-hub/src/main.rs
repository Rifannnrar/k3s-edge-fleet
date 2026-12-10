use axum::{
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const INDEX_HTML: &str = include_str!("../static/index.html");
/// Batas waktu maksimum sebuah peristiwa chaos dianggap masih relevan untuk
/// dihitung sebagai RTO. Mencegah RTO palsu bila pemulihan tidak pernah terjadi.
const CHAOS_RTO_WINDOW_MS: u64 = 120_000;
/// Jeda telemetri yang dianggap sebagai pemutusan sinyal (bukan sekadar jitter).
const SIGNAL_GAP_MS: u64 = 3_000;
const SA_TOKEN_PATH: &str = "/var/run/secrets/kubernetes.io/serviceaccount/token";
const SA_CA_PATH: &str = "/var/run/secrets/kubernetes.io/serviceaccount/ca.crt";

#[derive(Deserialize, Serialize, Clone, Debug)]
struct TelemetryInput {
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

#[derive(Serialize, Clone, Debug)]
struct DroneView {
    #[serde(flatten)]
    data: TelemetryInput,
    last_seen_ms: u64,
    age_ms: u64,
    status: String,
}

#[derive(Serialize, Clone, Debug, Default)]
struct NodeInfo {
    name: String,
    arch: String,
    os_image: String,
    ready: bool,
    ip: String,
}

#[derive(Serialize, Clone, Debug, Default)]
struct PodInfo {
    name: String,
    node: String,
    phase: String,
    restarts: u64,
    ip: String,
    app_label: String,
}

#[derive(Serialize, Clone, Debug)]
struct EventEntry {
    ts_ms: u64,
    kind: String,
    message: String,
}

struct K8sClient {
    http: reqwest::Client,
    token: String,
    base_url: String,
    namespace: String,
    in_cluster: bool,
}

impl K8sClient {
    fn new(namespace: String) -> Self {
        let in_cluster = fs::metadata(SA_TOKEN_PATH).is_ok();
        if in_cluster {
            let token = fs::read_to_string(SA_TOKEN_PATH)
                .unwrap_or_default()
                .trim()
                .to_string();
            let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(3));
            if let Ok(ca_bytes) = fs::read(SA_CA_PATH) {
                if let Ok(cert) = reqwest::Certificate::from_pem(&ca_bytes) {
                    builder = builder.add_root_certificate(cert);
                }
            }
            let http = builder.build().unwrap_or_else(|_| reqwest::Client::new());
            println!("[fleet-hub] Berjalan di dalam cluster K3s (namespace={})", namespace);
            Self {
                http,
                token,
                base_url: "https://kubernetes.default.svc".to_string(),
                namespace,
                in_cluster: true,
            }
        } else {
            println!("[fleet-hub] Berjalan dalam mode standalone (di luar K3s)");
            Self {
                http: reqwest::Client::new(),
                token: String::new(),
                base_url: String::new(),
                namespace,
                in_cluster: false,
            }
        }
    }

    async fn fetch_nodes(&self) -> Vec<NodeInfo> {
        if !self.in_cluster {
            return vec![];
        }
        let url = format!("{}/api/v1/nodes", self.base_url);
        let resp = match self.http.get(&url).bearer_auth(&self.token).send().await {
            Ok(r) => r,
            Err(_) => return vec![],
        };
        let json: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => return vec![],
        };

        let mut nodes = Vec::new();
        if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
            for item in items {
                let name = item["metadata"]["name"].as_str().unwrap_or("unknown").to_string();
                let arch = item["status"]["nodeInfo"]["architecture"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string();
                let os_image = item["status"]["nodeInfo"]["osImage"]
                    .as_str()
                    .unwrap_or("Linux")
                    .to_string();

                let mut ready = false;
                if let Some(conds) = item["status"]["conditions"].as_array() {
                    for c in conds {
                        if c["type"] == "Ready" && c["status"] == "True" {
                            ready = true;
                        }
                    }
                }

                let mut ip = String::new();
                if let Some(addrs) = item["status"]["addresses"].as_array() {
                    for a in addrs {
                        if a["type"] == "InternalIP" {
                            ip = a["address"].as_str().unwrap_or("").to_string();
                        }
                    }
                }

                nodes.push(NodeInfo {
                    name,
                    arch,
                    os_image,
                    ready,
                    ip,
                });
            }
        }
        nodes
    }

    async fn fetch_pods(&self) -> Vec<PodInfo> {
        if !self.in_cluster {
            return vec![];
        }
        let url = format!("{}/api/v1/namespaces/{}/pods", self.base_url, self.namespace);
        let resp = match self.http.get(&url).bearer_auth(&self.token).send().await {
            Ok(r) => r,
            Err(_) => return vec![],
        };
        let json: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => return vec![],
        };

        let mut pods = Vec::new();
        if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
            for item in items {
                let name = item["metadata"]["name"].as_str().unwrap_or("unknown").to_string();
                let app_label = item["metadata"]["labels"]["app"]
                    .as_str()
                    .unwrap_or("-")
                    .to_string();
                let node = item["spec"]["nodeName"].as_str().unwrap_or("pending").to_string();
                let mut phase = item["status"]["phase"].as_str().unwrap_or("Unknown").to_string();
                if item["metadata"]["deletionTimestamp"].is_string() {
                    phase = "Terminating".to_string();
                }
                let ip = item["status"]["podIP"].as_str().unwrap_or("-").to_string();

                let mut restarts = 0u64;
                if let Some(cs) = item["status"]["containerStatuses"].as_array() {
                    for c in cs {
                        restarts += c["restartCount"].as_u64().unwrap_or(0);
                    }
                }

                pods.push(PodInfo {
                    name,
                    node,
                    phase,
                    restarts,
                    ip,
                    app_label,
                });
            }
        }
        pods
    }

    async fn delete_pod(&self, pod_name: &str) -> Result<(), String> {
        if !self.in_cluster {
            return Err("Bukan mode in-cluster K3s".to_string());
        }
        let url = format!(
            "{}/api/v1/namespaces/{}/pods/{}",
            self.base_url, self.namespace, pod_name
        );
        let resp = self
            .http
            .delete(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("K8s API error: {}", resp.status()))
        }
    }

    async fn scale_deployment(&self, deployment: &str, replicas: u32) -> Result<(), String> {
        if !self.in_cluster {
            return Err("Bukan mode in-cluster K3s".to_string());
        }
        let url = format!(
            "{}/apis/apps/v1/namespaces/{}/deployments/{}",
            self.base_url, self.namespace, deployment
        );
        let body = serde_json::json!({
            "spec": { "replicas": replicas }
        });
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(&self.token)
            .header("Content-Type", "application/merge-patch+json")
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("K8s API scale error: {}", resp.status()))
        }
    }
}

struct AppState {
    drones: RwLock<HashMap<String, (TelemetryInput, u64)>>,
    nodes: RwLock<Vec<NodeInfo>>,
    pods: RwLock<Vec<PodInfo>>,
    events: RwLock<VecDeque<EventEntry>>,
    last_chaos_ts: RwLock<Option<u64>>,
    last_rto_ms: RwLock<Option<u64>>,
    k8s: K8sClient,
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

async fn push_event(state: &AppState, kind: &str, msg: String) {
    let mut ev = state.events.write().await;
    ev.push_front(EventEntry {
        ts_ms: epoch_ms(),
        kind: kind.to_string(),
        message: msg,
    });
    while ev.len() > 25 {
        ev.pop_back();
    }
}

async fn index_handler() -> impl IntoResponse {
    let mut response = Html(INDEX_HTML).into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        "no-store, no-cache, must-revalidate".parse().unwrap(),
    );
    response
}

async fn health_handler() -> impl IntoResponse {
    (StatusCode::OK, Json(serde_json::json!({"status": "ok"})))
}

async fn telemetry_handler(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<TelemetryInput>,
) -> impl IntoResponse {
    let now = epoch_ms();
    let pod_name = payload.pod_name.clone();
    let mut is_new_pod = false;
    let mut gap_ms = 0u64;

    {
        let mut drones = state.drones.write().await;
        match drones.get(&pod_name) {
            Some((_, last_seen)) => gap_ms = now.saturating_sub(*last_seen),
            None => is_new_pod = true,
        }
        drones.insert(pod_name.clone(), (payload, now));
    }

    // Pemulihan dikenali dari dua cara: pod *baru* muncul (kasus pod dihapus /
    // dijadwalkan ulang), atau pod lama kembali mengirim telemetri setelah
    // terputus (kasus container di-restart kubelet tanpa ganti nama pod).
    let recovered = is_new_pod || gap_ms > SIGNAL_GAP_MS;

    if recovered {
        let pending_chaos = {
            let mut chaos_ts = state.last_chaos_ts.write().await;
            let t0 = *chaos_ts;
            if t0.is_some() {
                *chaos_ts = None;
            }
            t0
        };

        match pending_chaos {
            Some(t0) => {
                let rto = now.saturating_sub(t0);
                if rto <= CHAOS_RTO_WINDOW_MS {
                    *state.last_rto_ms.write().await = Some(rto);
                    push_event(
                        &state,
                        "RECOVERED",
                        format!(
                            "Pod {} aktif kembali! Recovery Time (RTO): {} ms",
                            pod_name, rto
                        ),
                    )
                    .await;
                }
            }
            None => {
                if is_new_pod {
                    push_event(&state, "JOIN", format!("Pod {} bergabung ke armada", pod_name))
                        .await;
                }
            }
        }
    }

    StatusCode::OK
}

#[derive(Serialize)]
struct StateResponse {
    now_ms: u64,
    in_cluster: bool,
    last_rto_ms: Option<u64>,
    drones: Vec<DroneView>,
    nodes: Vec<NodeInfo>,
    pods: Vec<PodInfo>,
    events: Vec<EventEntry>,
}

async fn get_state_handler(State(state): State<Arc<AppState>>) -> Json<StateResponse> {
    let now = epoch_ms();
    let mut drone_views = Vec::new();

    {
        let mut drones = state.drones.write().await;
        drones.retain(|_, (_, seen)| now.saturating_sub(*seen) < 15_000);
        for (_, (data, seen)) in drones.iter() {
            let age_ms = now.saturating_sub(*seen);
            let status = if age_ms > 2800 {
                "SIGNAL_LOST".to_string()
            } else {
                "ACTIVE".to_string()
            };
            drone_views.push(DroneView {
                data: data.clone(),
                last_seen_ms: *seen,
                age_ms,
                status,
            });
        }
    }
    drone_views.sort_by(|a, b| a.data.pod_name.cmp(&b.data.pod_name));

    let nodes = state.nodes.read().await.clone();
    let pods = state.pods.read().await.clone();
    let events: Vec<EventEntry> = state.events.read().await.iter().cloned().collect();
    let last_rto_ms = *state.last_rto_ms.read().await;

    Json(StateResponse {
        now_ms: now,
        in_cluster: state.k8s.in_cluster,
        last_rto_ms,
        drones: drone_views,
        nodes,
        pods,
        events,
    })
}

async fn get_public_state_handler(state: State<Arc<AppState>>) -> Json<StateResponse> {
    let Json(mut snapshot) = get_state_handler(state).await;
    snapshot.nodes.retain(|node| {
        matches!(node.name.as_str(), "iov-server" | "raspy5" | "raspberrypi-a" | "raspberrypi-b")
    });
    for node in &mut snapshot.nodes {
        node.ip.clear();
    }
    for pod in &mut snapshot.pods {
        pod.ip.clear();
    }
    for drone in &mut snapshot.drones {
        drone.data.pod_ip.clear();
    }
    Json(snapshot)
}

#[derive(Deserialize)]
struct ChaosPodRequest {
    pod_name: Option<String>,
}

async fn chaos_kill_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChaosPodRequest>,
) -> impl IntoResponse {
    let target = {
        let name = req.pod_name.as_deref().filter(|name| !name.is_empty());
        let pods = state.pods.read().await;
        pods.iter()
            .find(|pod| is_running_controller(pod) && name.is_none_or(|name| name == pod.name))
            .map(|pod| pod.name.clone())
    };

    let Some(target) = target else { return inactive_controller(); };

    *state.last_chaos_ts.write().await = Some(epoch_ms());
    match state.k8s.delete_pod(&target).await {
        Ok(_) => {
            push_event(&state, "CHAOS_KILL", format!("Menghapus paksa pod {}", target)).await;
            (
                StatusCode::OK,
                Json(serde_json::json!({"ok": true, "killed": target})),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"ok": false, "error": e})),
        ),
    }
}

#[derive(Deserialize)]
struct CrashPodRequest {
    pod_ip: Option<String>,
    pod_name: Option<String>,
}

fn is_running_controller(pod: &PodInfo) -> bool {
    pod.app_label == "drone-controller" && pod.phase == "Running"
}

fn inactive_controller() -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({"ok": false, "error": "Pod drone-controller tidak aktif atau tidak ditemukan"})),
    )
}

async fn chaos_crash_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CrashPodRequest>,
) -> impl IntoResponse {
    let target = {
        let pods = state.pods.read().await;
        pods.iter()
            .find(|pod| is_running_controller(pod) && match req.pod_name.as_deref() {
                Some(name) => pod.name == name,
                None => req.pod_ip.as_deref() == Some(pod.ip.as_str()),
            })
            .and_then(|pod| Some((pod.name.clone(), pod.ip.parse::<std::net::IpAddr>().ok()?)))
    };
    let Some((label, ip)) = target else { return inactive_controller(); };
    let addr = std::net::SocketAddr::new(ip, 8081);
    let started = epoch_ms();
    let result = state.k8s.http.post(format!("http://{addr}/chaos/crash")).send().await;
    if !matches!(result, Ok(response) if response.status().is_success()) {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({"ok": false, "error": "Pod tidak mengonfirmasi perintah Crash"})),
        );
    }
    *state.last_chaos_ts.write().await = Some(started);
    push_event(
        &state,
        "CHAOS_CRASH",
        format!("Memicu aplikasi crash (exit 1) pada pod {}", label),
    )
    .await;
    (StatusCode::OK, Json(serde_json::json!({"ok": true})))
}

#[derive(Deserialize)]
struct ScaleRequest {
    replicas: u32,
}

async fn chaos_scale_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ScaleRequest>,
) -> impl IntoResponse {
    let replicas = req.replicas.clamp(1, 40);
    if replicas == 40 {
        let nodes = state.nodes.read().await;
        let all_demo_nodes_ready = ["iov-server", "raspy5", "raspberrypi-a", "raspberrypi-b"]
            .iter()
            .all(|name| nodes.iter().any(|node| node.name == *name && node.ready));
        if !all_demo_nodes_ready {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "Benchmark 40 pod perlu semua 4 node demo berstatus Ready"
                })),
            );
        }
    }
    match state.k8s.scale_deployment("drone-controller", replicas).await {
        Ok(_) => {
            push_event(
                &state,
                "SCALE",
                format!("Scaling deployment drone-controller -> {} replika", replicas),
            )
            .await;
            (StatusCode::OK, Json(serde_json::json!({"ok": true, "replicas": replicas})))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"ok": false, "error": e})),
        ),
    }
}

#[tokio::main]
async fn main() {
    let ns = env::var("K8S_NAMESPACE").unwrap_or_else(|_| "edge-fleet".to_string());
    let port = env::var("PORT").unwrap_or_else(|_| "8080".to_string());

    let state = Arc::new(AppState {
        drones: RwLock::new(HashMap::new()),
        nodes: RwLock::new(Vec::new()),
        pods: RwLock::new(Vec::new()),
        events: RwLock::new(VecDeque::new()),
        last_chaos_ts: RwLock::new(None),
        last_rto_ms: RwLock::new(None),
        k8s: K8sClient::new(ns),
    });

    // Background K3s cluster watcher
    let watcher_state = state.clone();
    tokio::spawn(async move {
        let mut prev_node_ready: HashMap<String, bool> = HashMap::new();
        loop {
            let nodes = watcher_state.k8s.fetch_nodes().await;
            for n in &nodes {
                if let Some(&was_ready) = prev_node_ready.get(&n.name) {
                    if was_ready != n.ready {
                        let status_str = if n.ready { "Ready" } else { "NotReady" };
                        push_event(
                            &watcher_state,
                            if n.ready { "NODE_UP" } else { "NODE_DOWN" },
                            format!("Node {} ({}) berubah status -> {}", n.name, n.arch, status_str),
                        )
                        .await;
                    }
                }
                prev_node_ready.insert(n.name.clone(), n.ready);
            }
            let pods = watcher_state.k8s.fetch_pods().await;
            *watcher_state.nodes.write().await = nodes;
            *watcher_state.pods.write().await = pods;
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    });

    if let Ok(public_port) = env::var("PUBLIC_PORT") {
        let public_app = Router::new()
            .route("/", get(index_handler))
            .route("/healthz", get(health_handler))
            .route("/api/state", get(get_public_state_handler))
            .route("/api/chaos/kill-pod", post(chaos_kill_handler))
            .route("/api/chaos/crash-pod", post(chaos_crash_handler))
            .route("/api/chaos/scale", post(chaos_scale_handler))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind(("0.0.0.0", public_port.parse::<u16>().unwrap()))
            .await
            .expect("Gagal membuka port dashboard publik");
        tokio::spawn(async move {
            axum::serve(listener, public_app).await.unwrap();
        });
    }

    let app = Router::new()
        .route("/", get(index_handler))
        .route("/healthz", get(health_handler))
        .route("/api/telemetry", post(telemetry_handler))
        .route("/api/state", get(get_state_handler))
        .route("/api/chaos/kill-pod", post(chaos_kill_handler))
        .route("/api/chaos/crash-pod", post(chaos_crash_handler))
        .route("/api/chaos/scale", post(chaos_scale_handler))
        .with_state(state);

    let addr = format!("0.0.0.0:{}", port);
    println!("[fleet-hub] Server berjalan di http://{}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
