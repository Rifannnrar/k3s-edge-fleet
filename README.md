# K3s Edge Fleet — Simulasi Armada Drone Otonom

Proyek edge computing untuk mendemonstrasikan orkestrasi aplikasi pada cluster K3s heterogen: satu server `amd64` dan tiga Raspberry Pi worker `arm64`. Setiap replika `drone-controller` mewakili satu drone virtual; `fleet-hub` mengumpulkan telemetri dan menampilkan kondisi armada pada dashboard 3D.

Alamat dashboard demo tidak dicantumkan pada repositori publik.

## Tujuan

- Menjalankan aplikasi container di perangkat edge dengan resource terbatas.
- Mengamati penjadwalan, pemerataan pod, rolling restart, dan self-healing K3s.
- Mengirim telemetri drone virtual dari node `amd64` dan `arm64` ke satu hub.
- Memantau node, pod, dan simulasi armada lewat dashboard web.

## Arsitektur

```mermaid
flowchart LR
  Browser[Browser / Cloudflare Tunnel] -->|HTTPS| Hub
  subgraph K3s[Cluster K3s melalui Tailscale]
    Server[iov-server · amd64 · control plane]
    Hub[fleet-hub · Rust/Axum · NodePort 30080]
    PiA[raspberrypi-a · arm64]
    PiB[raspberrypi-b · arm64]
    Pi5[raspy5 · arm64]
    Drones[40 drone-controller Pods]
    Server --> Hub
    PiA --> Drones
    PiB --> Drones
    Pi5 --> Drones
    Drones -->|HTTP JSON telemetry| Hub
    Hub -->|Kubernetes API via RBAC| Server
  end
```

`fleet-hub` ditempatkan pada node `amd64`. Deployment `drone-controller` memakai topology spread untuk menyebarkan replika ke empat node. Manifest publik mengatur telemetry melalui DNS Service cluster yang sudah berhasil di-resolve oleh kedua worker. Perubahan ConfigMap ini belum diterapkan ke cluster yang sedang berjalan; konfigurasi lama tetap aktif sampai manifest diterapkan dan rollout dijalankan. NodePort tetap tersedia untuk akses dashboard dan pemeriksaan health.

## Teknologi

| Teknologi | Penggunaan |
|---|---|
| Rust 2021 | Implementasi backend hub dan simulator drone |
| Axum, Tokio, Reqwest, Serde | HTTP API asinkron, pemantauan Kubernetes, dan serialisasi JSON |
| TCP sockets (`std::net`) | Pengiriman telemetri HTTP dan endpoint health/chaos pada simulator |
| K3s / Kubernetes | Penjadwalan pod, Deployment, Service, probe, rolling update, dan pemulihan |
| containerd (`k3s ctr`) | Runtime image pada setiap node K3s |
| Docker | Build image multi-stage untuk aplikasi Rust |
| Tailscale | Jalur privat antar server, worker, dan operator |
| Flannel WireGuard | Jaringan overlay pod antar-node |
| YAML Kubernetes | Namespace, RBAC, ConfigMap, Deployment, dan Service |
| HTML, CSS, JavaScript, WebGL Canvas | Dashboard armada 3D tanpa framework 3D eksternal |
| Cloudflare Tunnel | Publikasi dashboard pada subdomain tanpa membuka port router |
| Git dan GitHub | Version control dan penyimpanan kode proyek |

## Komponen

- **`fleet-hub/`** — API untuk menerima telemetri (`POST /api/telemetry`), menyajikan kondisi (`GET /api/state`), dan mengirim aksi scale/kill/crash ke Kubernetes. Membaca status node dan pod melalui ServiceAccount dengan RBAC terbatas.
- **`drone-controller/`** — Simulator satu drone per Pod. Mengirim posisi, target, kecepatan, mode, baterai, identitas Pod/node, dan arsitektur secara berkala.
- **`fleet-hub/static/index.html`** — Dashboard WebGL 3D, daftar node/pod, telemetri, dan kontrol demonstrasi.
- **`manifests/`** — Konfigurasi deklaratif untuk namespace, izin hub, pengaturan simulator, Deployment, Service, probe kesehatan, batas resource, dan pemerataan Pod.

## Hasil demonstrasi terakhir

Diperiksa pada 11 Desember 2026:

- 4/4 node `Ready`: `iov-server` (`amd64`) serta `raspberrypi-a`, `raspberrypi-b`, dan `raspy5` (`arm64`).
- Deployment `drone-controller`: 40/40 replika tersedia, 10 Pod pada setiap node.
- Dashboard menerima 40 telemetri drone aktif. Total 41 Pod di namespace mencakup 40 simulator dan satu `fleet-hub`.
- DNS `fleet-hub.edge-fleet.svc.cluster.local` berhasil di-resolve dari Pod pada `raspberrypi-a` dan `raspberrypi-b`.
- **Kill:** Pod lama di `raspy5` diganti Pod baru; Last RTO yang tercatat 1.288 ms.
- **Crash:** container pulih dalam Pod yang sama; `RESTARTS` berubah dari 0 menjadi 1.
- Uji pemutusan worker belum dilakukan pada sesi pengambilan bukti ini.

## Menjalankan demonstrasi pada cluster yang sudah tersedia

Langkah ini mengasumsikan cluster K3s telah dipasang dan keempat node memang disiapkan untuk proyek ini. Langkah ini tidak memasang ulang K3s atau mengubah layanan agent pada perangkat.

### 1. Hubungkan operator melalui Tailscale

Masuk ke control plane menggunakan SSH melalui Tailscale dengan konfigurasi akses lokal Anda. Nama host, akun, port, dan alamat Tailnet sengaja tidak disimpan di repositori. Setelah masuk, periksa node:

```bash
sudo k3s kubectl get nodes -o wide -L kubernetes.io/arch
```

Pastikan keempat node berstatus `Ready` dan arsitekturnya benar.

### 2. Terapkan manifest dan periksa rollout

Dari direktori repositori di server:

```bash
cd /path/to/k3s-edge-fleet
sudo k3s kubectl apply -f manifests/
sudo k3s kubectl -n edge-fleet rollout restart deployment/fleet-hub deployment/drone-controller
sudo k3s kubectl -n edge-fleet rollout status deployment/fleet-hub
sudo k3s kubectl -n edge-fleet rollout status deployment/drone-controller
```

Periksa replika dan penempatannya:

```bash
sudo k3s kubectl -n edge-fleet get deployments
sudo k3s kubectl -n edge-fleet get pods -o wide
```

Target konfigurasi saat ini adalah 40 Pod `drone-controller`, idealnya 10 per node saat seluruh node siap. Manifest memakai image lokal `IfNotPresent`; `kubectl apply` tidak membangun ulang image. Jika kode image berubah, build untuk arsitektur yang sesuai dan impor image ke containerd K3s pada node terkait sebelum rollout.

### 3. Uji DNS Service dari worker `raspberrypi-a` dan `raspberrypi-b`

Pilih Pod `drone-controller` yang sudah berjalan pada masing-masing worker, lalu jalankan `getent` di dalam Pod. Pemeriksaan ini hanya membaca DNS dan tidak membuat workload baru:

```bash
kubectl -n edge-fleet get pods -l app=drone-controller \
  --field-selector spec.nodeName=raspberrypi-a -o wide
kubectl -n edge-fleet exec <pod-di-raspberrypi-a> -- \
  getent ahostsv4 fleet-hub.edge-fleet.svc.cluster.local

kubectl -n edge-fleet get pods -l app=drone-controller \
  --field-selector spec.nodeName=raspberrypi-b -o wide
kubectl -n edge-fleet exec <pod-di-raspberrypi-b> -- \
  getent ahostsv4 fleet-hub.edge-fleet.svc.cluster.local
```

Hasilnya menampilkan ClusterIP Service `fleet-hub`. Pada pemeriksaan 11 Desember 2026, kedua worker berhasil me-resolve nama Service ke ClusterIP milik Service `fleet-hub`.

Telemetry dikirim melalui DNS Service cluster. NodePort tetap tersedia untuk dashboard dan pemeriksaan health dari Tailnet. Untuk pemeriksaan, gunakan alamat server yang diberikan secara terpisah:

```bash
curl -fsS http://<ALAMAT_TAILSCALE_SERVER>:30080/healthz
```

Respons yang diharapkan: `{"status":"ok"}`. `HUB_URL` dapat diperiksa pada `manifests/02-configmap.yaml`.

### 4. Pantau dashboard dan jalankan demo

Buka dashboard demo menggunakan alamat yang dibagikan terpisah. Amati jumlah drone aktif, kartu node, lokasi Pod, mode, baterai, dan riwayat event.

- **Scaling:** gunakan kontrol Scale pada dashboard atau `sudo k3s kubectl -n edge-fleet scale deployment/drone-controller --replicas=40`.
- **Rolling restart:** setelah memperbarui ConfigMap atau image, jalankan rollout restart dan tunggu `rollout status`.
- **Kill:** pilih Pod pada dashboard lalu tekan Kill. ReplicaSet membuat Pod pengganti dengan nama baru.
- **Crash:** pilih Pod lalu tekan Crash. Kubelet memulai ulang container di Pod yang sama dan nilai `RESTARTS` bertambah.

Uji perubahan status worker hanya pada perangkat yang secara khusus dialokasikan untuk cluster ini dan setelah pengguna lain menyetujui. Jangan hentikan `k3s-agent` pada perangkat yang masih menjalankan cluster atau proyek orang lain.

## Troubleshooting singkat

| Gejala | Pemeriksaan |
|---|---|
| Worker `NotReady` | Periksa koneksi Tailscale ke API server port 6443 dan `journalctl -u k3s-agent`; jangan restart agent perangkat bersama tanpa koordinasi. |
| `ImagePullBackOff` atau image tidak ditemukan | Pastikan image untuk arsitektur node tersedia di `sudo k3s ctr images list`. Docker dan containerd K3s memiliki penyimpanan image terpisah. |
| DNS Service tidak ter-resolve | Periksa Pod CoreDNS, Service `kube-dns`, dan hasil `nslookup` dari Pod pada node terkait. |
| Dashboard tampil tetapi drone tidak aktif | Periksa `HUB_URL` pada ConfigMap, akses NodePort dari worker, dan log Pod `drone-controller`. |
| Dashboard domain tidak terbuka | Periksa DNS hostname Cloudflare, status tunnel, dan alamat service lokal yang menjadi tujuan tunnel. NodePort melalui Tailnet dapat digunakan untuk diagnosis. |

## Struktur repositori

```text
fleet-hub/                   API Rust dan dashboard WebGL
  src/main.rs                API, Kubernetes watcher, chaos actions
  static/index.html          Tampilan dashboard 3D
  Dockerfile                 Build multi-stage untuk fleet-hub
drone-controller/            Simulator telemetri Rust
  src/main.rs                Simulasi gerak, telemetri, health, dan crash
  Dockerfile                 Build multi-stage untuk drone-controller
manifests/                   Manifest Kubernetes untuk namespace dan aplikasi
penjelasan.md                Ringkasan penjelasan proyek untuk presentasi
```

## Catatan keamanan

Dashboard demo saat ini dapat diakses tanpa login melalui domain publik dan memiliki kontrol yang dapat mengubah Pod atau jumlah replika. Gunakan hanya untuk demonstrasi; jangan hubungkan ke workload penting atau data sensitif. Token K3s, password, private key, dan kredensial Cloudflare tidak boleh disimpan di repositori.
