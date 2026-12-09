# K3s Edge Fleet — Autonomous Edge Fleet & Chaos Telemetry Twin

Proyek Tugas Besar Orkestrasi Edge Computing menggunakan **K3s (Lightweight Kubernetes)** melalui **Tailscale**. Topologi demo mencakup `iov-server` sebagai control plane `amd64` dan tiga worker `arm64` (`raspy5`, `raspberrypi-a`, dan `raspberrypi-b`). Kedua layanan ditulis dengan Rust.

## Komponen
- **`fleet-hub/`**: Backend API (`axum` + `tokio` + `reqwest`), K3s API Watcher (RBAC), dan Web Dashboard Digital Twin (HTML5 Canvas dengan *Air Design System*). Menyediakan `/healthz` untuk *readiness* & *liveness probe*.
- **`drone-controller/`**: Simulator telemetri armada otonom (`std::net::TcpStream` + `serde_json`) dengan dukungan `ConfigMap` (`v1/ECO`, `v2/TURBO`), `/healthz`, dan endpoint `/chaos/crash` pada port `8081`.
- **`manifests/`**: Berkas deklaratif Kubernetes (`Namespace`, `RBAC`, `ConfigMap`, `Deployment`, `Service`) dengan *health probe*, `securityContext` non-root + *read-only root filesystem*, dan `topologySpreadConstraints` antar-node.
- **Dockerfile**: multi-stage (`rust:1-slim-trixie` → `debian:trixie-slim`), build native per arsitektur atau via `docker buildx --platform`.
- **`MODUL_K3S_PRAKTIKUM.md`**: Naskah lengkap modul praktikum beserta bab troubleshooting lapangan.
- **`IMPLEMENTATION_PLAN_K3S.md`**: Rencana implementasi & pembagian tugas tim 4 orang. Dokumen ini sengaja **tidak di-commit** (lihat `.gitignore`) karena bersifat internal tim.
