# Rencana Implementasi Tugas Besar: Orkestrasi Edge Computing dengan K3s
**Topik:** *Autonomous Edge Fleet & Chaos Telemetry Twin* (2-Node Heterogeneous Cluster: Server Lab `iov-server` `x86_64` + Raspberry Pi 5 `raspy5` `arm64` via Tailscale)

---

## 1. Gambaran Umum Proyek
Proyek ini bertujuan membangun **modul praktikum sekaligus demo langsung** mengenai orkestrasi layanan Edge Computing menggunakan **K3s (Lightweight Kubernetes)**. Sistem yang diorkestrasi adalah simulasi **Armada Drone Otonom (Edge Fleet)** yang dipantau secara *real-time* melalui Web Dashboard (*Digital Twin*), lengkap dengan fitur pengujian ketahanan (*Chaos Engineering*).

### Mengapa Studi Kasus Ini?
- **Visual & Interaktif:** Peta armada drone bergerak secara *live* di browser, menampilkan pod dan node (`Laptop` vs `Raspy5`) mana yang sedang mengendalikan tiap drone.
- **Heterogeneous Multi-Arch:** Membuktikan 1 manifest Kubernetes dapat menjalankan container di dua arsitektur prosesor berbeda (`amd64` dan `arm64`).
- **Demonstrasi Orkestrasi Nyata:** Mendemonstrasikan *Self-Healing*, *Horizontal Scaling*, *Zero-Downtime Rolling Update*, dan *Node Failover* secara langsung.

---

## 2. Arsitektur Sistem

```mermaid
flowchart LR
    subgraph "Node 1: Master / Control Plane (Laptop - amd64)"
        K3S_M["k3s server (Control Plane + API)"]
        HUB["Pod: fleet-hub (FastAPI + Web UI)"]
        UI["Browser Dashboard (Digital Twin + Chaos UI)"]
        K3S_M <-->|"RBAC API Watch (Nodes & Pods)"| HUB
        HUB <-->|"HTTP / Live Polling"| UI
    end

    subgraph "Mesh VPN: Tailscale (tailscale0)"
        TS(("Tailscale Tunnel"))
    end

    subgraph "Node 2: Edge Worker (Raspberry Pi 5 - arm64)"
        K3S_W["k3s agent (Kubelet + Containerd)"]
        DC1["Pod: drone-controller-1"]
        DC2["Pod: drone-controller-2"]
        K3S_W --- DC1
        K3S_W --- DC2
    end

    K3S_M <--> TS <--> K3S_W
    DC1 -->|"Telemetry POST /api/telemetry"| HUB
    DC2 -->|"Telemetry POST /api/telemetry"| HUB
```

### Komponen Utama
1. **`fleet-hub` (Master / `iov-server` - `100.70.219.10`):**
   - Berjalan di `iov-server` (`amd64`), terekspos lewat `NodePort` pada `http://100.70.219.10:30080`.
   - Memiliki `ServiceAccount` dengan izin RBAC untuk membaca status `Nodes` dan `Pods` dari Kubernetes API Server (`https://kubernetes.default.svc`), serta izin menghapus pod `drone-controller` untuk tombol **Chaos Kill**.
   - Menyajikan **Web Dashboard (Air Design System)** berisi Peta Drone (HTML5 Canvas), Topologi Cluster Live, dan panel kontrol Chaos.
2. **`drone-controller` (Worker / `raspy5` `arm64` & Scalable ke `iov-server` `amd64`):**
   - Berjalan di `raspy5` (`100.107.247.105`) dan `iov-server`, dapat di-*scale* hingga 10 replika.
   - Menghitung simulasi pergerakan drone (koordinat X/Y, baterai, kecepatan, status misi) sesuai mode dari `ConfigMap` (`v1: Eco` atau `v2: Turbo`).
   - Mengirim telemetri ke `fleet-hub` setiap 700 ms beserta identitas **Nama Pod**, **Nama Node**, dan **Arsitektur (`x86_64`/`aarch64`)**.

---

## 3. Pembagian Tugas Tim (4 Orang)

| Anggota | Peran | Tanggung Jawab Teknis | Bagian Penulisan Modul | Peran Saat Demo |
| :--- | :--- | :--- | :--- | :--- |
| **Anggota 1** | **Cluster Architect** *(Master: Laptop)* | Instalasi `k3s server` dengan `--flannel-iface=tailscale0`, setup `kubectl`, dan manajemen jaringan cluster. | **Dasar Teori** (K3s vs Docker Compose, arsitektur Master-Worker) & **Bagian A** (Instalasi 2-Node). | Operator CLI (`kubectl get nodes/pods -w`, `scale`, `rollout`). |
| **Anggota 2** | **Edge Node Engineer** *(Worker: Raspy5)* | Setup `k3s agent` di `raspy5` (`arm64`), build/import image Docker ARM64 ke `k3s ctr`. | **Alat & Bahan**, topologi *Multi-Arch*, & **Bagian E** (*Node Failure & Failover*). | Operator `raspy5`, pantau `free -h`/`htop`, eksekusi simulasi node mati (`systemctl stop k3s-agent`). |
| **Anggota 3** | **Backend & Manifest Dev** | Membuat service `drone-controller` + endpoint `/chaos/crash`, menyusun seluruh YAML (`Deployment`, `Service`, `ConfigMap`, `RBAC`). | **Bagian B** (Deploy & RBAC) & **Bagian D** (*Rolling Update v1 $\to$ v2* & `ConfigMap`). | Menjelaskan manifest YAML & memandu demo *Rolling Update* dan *Scaling*. |
| **Anggota 4** | **Dashboard, QA & Doc Lead** | Membuat `fleet-hub` (Web UI + K3s Watcher), mengukur metrik RTO (*Recovery Time*) & RAM, merapikan modul. | **Tujuan**, **Bagian C** (*Scaling & Observability*), **Tabel Benchmark**, **Tugas**, & **Referensi**. | Presenter Dashboard Live, menekan tombol **Chaos Kill Pod**, & paparan hasil benchmark. |

---

## 4. Struktur Direktori Proyek
Seluruh kode dan manifest akan ditempatkan pada folder `k3s-edge-fleet/`:

```text
k3s-edge-fleet/
├── fleet-hub/
│   ├── Dockerfile          # Multi-arch debian:trixie-slim + Rust binary
│   ├── Cargo.toml          # axum, tokio, reqwest (rustls-tls), serde
│   ├── src/main.rs         # API + K3s API Watcher + Chaos endpoint
│   └── static/
│       └── index.html      # Dashboard Digital Twin (embedded via include_str!)
├── drone-controller/
│   ├── Dockerfile          # Multi-arch debian:trixie-slim + Rust binary
│   ├── Cargo.toml          # serde, serde_json (pure std TcpStream)
│   └── src/main.rs         # Simulator telemetri armada & ConfigMap reader
├── manifests/
│   ├── 00-namespace.yaml   # Namespace: edge-fleet
│   ├── 01-rbac.yaml        # ServiceAccount + Role/ClusterRole untuk fleet-hub
│   ├── 02-configmap.yaml   # Konfigurasi mode penerbangan (v1/v2) & interval
│   ├── 03-fleet-hub.yaml   # Deployment (pinned ke Master) + NodePort Service
│   └── 04-drone-ctrl.yaml  # Deployment (replicas + resource limits) + Service
└── MODUL_K3S_PRAKTIKUM.md  # Naskah lengkap Modul Praktikum untuk dikumpulkan
```

---

## 5. Tahapan Implementasi (Step-by-Step)

### Fase 1 — Pengembangan Aplikasi & Container (Laptop)
1. Membangun `drone-controller` (`controller.py` + `Dockerfile`).
2. Membangun `fleet-hub` (`app.py` + `index.html` + `Dockerfile`).
3. Menyiapkan seluruh manifest Kubernetes di `manifests/`.
4. Menguji aplikasi secara lokal sebelum masuk ke cluster K3s.

### Fase 2 — Setup Cluster K3s 2-Node via Tailscale
> **Prasyarat:** Server Lab (`iov-server`) dan Raspberry Pi 5 (`raspy5`) sama-sama aktif dan terhubung di jaringan Tailscale.

1. **Di Server Lab (`iov-server` - Master `100.70.219.10`):**
   - Instal K3s Server menggunakan interface Tailscale (`tailscale0`) dengan `--flannel-backend=wireguard-native` dan `--cluster-cidr=10.244.0.0/16` (bebas bentrok hotspot):
     ```bash
     curl -sfL https://get.k3s.io | INSTALL_K3S_EXEC="server --flannel-iface=tailscale0 --flannel-backend=wireguard-native --node-ip=100.70.219.10 --cluster-cidr=10.244.0.0/16 --service-cidr=10.245.0.0/16 --write-kubeconfig-mode=644 --disable=traefik" sh -
     ```
   - Ambil *node token* dari `/var/lib/rancher/k3s/server/node-token`.
2. **Di Raspberry Pi 5 (`raspy5` - Worker `100.107.247.105`):**
   - Pastikan `cgroup_memory=1 cgroup_enable=memory` aktif di `/boot/firmware/cmdline.txt` dan UFW mengizinkan `51820/udp` & `10250/tcp`.
   - Instal K3s Agent dan gabungkan ke Master:
     ```bash
     curl -sfL https://get.k3s.io | K3S_URL=https://100.70.219.10:6443 K3S_TOKEN=<TOKEN> INSTALL_K3S_EXEC="agent --flannel-iface=tailscale0 --node-ip=100.107.247.105" sh -
     ```
3. **Verifikasi Cluster:**
   - Jalankan `kubectl get nodes -o wide` di `iov-server`, pastikan kedua node berstatus `Ready` dengan arsitektur `amd64` dan `arm64`.

### Fase 3 — Build & Import Image + Deploy Manifest
1. Build image `fleet-hub:latest` dan `drone-controller:latest` di masing-masing arsitektur (`amd64` di `iov-server`, `arm64` di `raspy5`), lalu impor ke runtime containerd K3s (`k3s ctr images import`).
2. Terapkan semua manifest:
   ```bash
   kubectl apply -f manifests/
   ```
3. Akses Dashboard di browser melalui `http://100.70.219.10:30080`.

### Fase 4 — Eksekusi 5 Skenario Demo & Pengukuran Benchmark
1. **Skenario 1 — Multi-Arch Verification:** Cek `kubectl get pods -n edge-fleet -o wide` dan pastikan pod berjalan di kedua node.
2. **Skenario 2 — Horizontal Scaling:** `kubectl scale deployment drone-controller --replicas=4 -n edge-fleet`, amati pembagian beban drone di Dashboard.
3. **Skenario 3 — Self-Healing (Chaos Kill):** Klik tombol **Kill Pod** pada dashboard (atau `kubectl delete pod`), catat waktu *Recovery Time Objective* (RTO) dari terputus hingga kembali terkendali.
4. **Skenario 4 — Rolling Update (`v1` $\to$ `v2`):** Ubah `ConfigMap` / `APP_VERSION` ke `v2` (`Turbo Mode`) dan jalankan `kubectl rollout restart deployment/drone-controller -n edge-fleet`. Buktikan *zero-downtime*.
5. **Skenario 5 — Node Failure & Failover:** Hentikan `k3s-agent` di `raspy5` (`sudo systemctl stop k3s-agent`), amati status `raspy5` menjadi `NotReady` dan K3s otomatis menjadwalkan ulang pod ke Laptop.

### Fase 5 — Finalisasi Modul Praktikum
- Mengumpulkan seluruh tangkapan layar (*screenshot*) dari Fase 2–4 serta tabel metrik perbandingan (RAM K3s vs Docker Compose, RTO Self-Healing).
- Menyusun dokumen final Modul Praktikum K3s.

---

## 6. Checklist Kesiapan
- [ ] Kode `fleet-hub` & `drone-controller` selesai dibuat
- [ ] Manifest YAML (`00` s.d. `04`) selesai dibuat
- [ ] `raspy5` dinyalakan & terhubung ke Tailscale
- [ ] K3s 2-node (`repfun` + `raspy5`) berstatus `Ready`
- [ ] Seluruh 5 skenario demo berhasil diuji & didokumentasikan
- [ ] Naskah Modul Praktikum K3s final siap dikumpulkan
