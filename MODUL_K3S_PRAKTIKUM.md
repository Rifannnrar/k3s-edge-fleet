# MODUL PRAKTIKUM: ORKESTRASI LAYANAN EDGE COMPUTING DENGAN K3S
**Studi Kasus:** *Autonomous Edge Fleet & Chaos Telemetry Twin* pada Cluster Multi-Node (`x86_64` + `arm64`)

---

## TUJUAN
1. Mahasiswa mampu menjelaskan perbedaan pengelolaan container tunggal (*Docker Compose*) dengan sistem orkestrasi (*Kubernetes / K3s*) pada lingkungan Edge Computing.
2. Mahasiswa mampu membangun cluster K3s multi-node lintas arsitektur (*heterogeneous cluster*: `amd64` dan `arm64`) melalui jaringan mesh VPN Tailscale.
3. Mahasiswa mampu mendefinisikan *manifest* deklaratif Kubernetes (`Namespace`, `ServiceAccount`, `RBAC`, `ConfigMap`, `Deployment`, `Service`, dan `Resource Limits`).
4. Mahasiswa mampu menguji fitur inti orkestrasi: *Horizontal Scaling*, *Zero-Downtime Rolling Update*, *Self-Healing* (*Pod Kill* / *Crash*), serta *Node Failover*.

---

## ALAT DAN BAHAN
1. **Node 1 (Control Plane / Master):** Server Lab `iov-server` (`x86_64` / `amd64`, Debian 12 Bookworm), RAM 7.7 GB, terpasang Docker dan Tailscale (`100.70.219.10`).
2. **Edge Worker:** Tiga Raspberry Pi `arm64` yang menjalankan K3s Agent. `raspy5` (`100.107.247.105`) menjadi sumber image ARM64 untuk `raspberrypi-a` (`100.106.138.83`) dan `raspberrypi-b` (`100.73.125.0`).
3. **Client / Operator:** Laptop dengan browser untuk memantau Web Dashboard (`http://100.70.219.10:30080`) dan akses SSH ke cluster.
4. **Jaringan:** Koneksi Tailscale aktif antara Master (`tailscale0`) dan Worker (`tailscale0`).
5. **Kode Sumber Proyek:** Folder `k3s-edge-fleet/` berisi layanan `fleet-hub` (Rust + Axum + HTML5 Canvas Air Design System), `drone-controller` (Rust), dan berkas manifest YAML.

---

## DASAR TEORI

### 1. Dari Docker Compose ke K3s di Edge Computing
Pada modul sebelumnya, layanan IoT dijalankan menggunakan `docker compose` pada satu mesin (Raspberry Pi). Pendekatan tersebut memadai untuk skala kecil, namun memiliki keterbatasan saat sistem berkembang:
- **Tidak ada penjadwalan lintas mesin:** Jika satu perangkat edge kelebihan beban atau mati, container tidak dapat berpindah otomatis ke node lain.
- **Pemulihan terbatas:** Jika seluruh host atau daemon bermasalah, layanan berhenti total tanpa orkestrasi cluster.
- **Pembaruan layanan (*update*):** Umumnya menyebabkan jeda (*downtime*) singkat saat container dihentikan dan dibangun ulang.

**K3s** adalah distribusi Kubernetes ringan (*Lightweight Kubernetes*) bersertifikat CNCF yang dikemas dalam satu binary tunggal (< 100 MB) dengan runtime `containerd` bawaan. K3s memangkas komponen cloud yang berat sehingga mampu berjalan dengan konsumsi RAM sekitar **500 MB** di Control Plane dan jauh lebih ringan di Worker (*Agent*), sangat ideal untuk perangkat edge seperti Raspberry Pi.

### 2. Arsitektur Master–Worker & Multi-Architecture Edge Cluster
Dalam cluster K3s terdapat dua peran utama:
- **K3s Server (Control Plane / Master):** Menjalankan API Server (`6443`), Scheduler, Controller Manager, dan datastore (`sqlite`/`etcd`).
- **K3s Agent (Worker):** Menjalankan `kubelet` dan `containerd` untuk mengeksekusi *Pod* sesuai instruksi Scheduler.

Dengan memanfaatkan label bawaan `kubernetes.io/arch` (`amd64` dan `arm64`) serta `nodeSelector`, satu cluster dapat menggabungkan laptop/server `x86_64` dengan perangkat edge `arm64` melalui jaringan terenkripsi **Tailscale (`tailscale0`)**.

### 3. Komponen Utama Kubernetes yang Dipraktikkan
- **Namespace:** Isolasi logis sumber daya proyek (`edge-fleet`).
- **Deployment & ReplicaSet:** Menjamin jumlah replika *Pod* selalu sesuai kondisi yang diinginkan (*desired state*) dan menyediakan mekanisme *Rolling Update* tanpa *downtime*.
- **Service (`ClusterIP` & `NodePort`):** Menyediakan alamat DNS internal stabil (`fleet-hub.edge-fleet.svc.cluster.local`) dan akses eksternal ke dashboard (`NodePort 30080`).
- **ConfigMap:** Memisahkan konfigurasi aplikasi (`APP_VERSION`, `FLIGHT_MODE`) dari kode binary container.
- **RBAC (`ServiceAccount`, `ClusterRole`, `Role`):** Memberikan izin akses terbatas ke Kubernetes API agar aplikasi `fleet-hub` dapat memantau status Node/Pod dan menjalankan simulasi *Chaos*.

---

## LANGKAH KERJA

### Bagian A — Persiapan Binary & Container Image (Pure Rust)
Seluruh layanan ditulis menggunakan bahasa **Rust** agar konsumsi RAM tiap pod sangat kecil ($\approx 2\text{--}4\text{ MB}$ RSS) dan tahan saat dilakukan *scaling* banyak replika.

Kedua `Dockerfile` bersifat **multi-stage**: tahap `builder` mengompilasi binary Rust di dalam container (tidak perlu `cargo build` manual di host), tahap runtime hanya menyalin binary ke `debian:trixie-slim` dan menjalankannya sebagai user non-root (`uid 10001`).

1. **Build Image di Node 1 (Laptop `amd64`):**
   ```bash
   cd k3s-edge-fleet/fleet-hub
   docker build -t edge-fleet/fleet-hub:latest .

   cd ../drone-controller
   docker build -t edge-fleet/drone-controller:latest .
   ```
2. **Build Image di Node 2 (Raspberry Pi 5 `arm64`):**
   ```bash
   cd ~/k3s-edge-fleet/drone-controller
   docker build -t edge-fleet/drone-controller:latest .
   ```
3. **(Opsional) Cross-build dari satu mesin menggunakan `buildx`:**
   ```bash
   # Dari laptop amd64, hasilkan image arm64 untuk raspy5
   docker buildx build --platform linux/arm64 \
     -t edge-fleet/drone-controller:latest --load ./drone-controller
   ```
   > **Catatan:** build multi-stage memerlukan koneksi internet pada tahap `builder` untuk mengunduh dependency crate. Bila node edge offline, gunakan build native seperti langkah 1–2 lalu impor image via `k3s ctr images import`.

---

### Bagian B — Instalasi Cluster K3s 4-Node via Tailscale
Konfirmasi IP tiap perangkat dengan `tailscale ip -4`. Tiap worker perlu menjangkau `iov-server` di `100.70.219.10:6443` untuk koneksi ke control plane dan UDP `51820` antar-node untuk overlay Flannel WireGuard.

1. **Prasyarat Kernel & Firewall di Setiap Worker:**
   Aktifkan *memory cgroup* pada `/boot/firmware/cmdline.txt` agar `k3s-agent` dapat berjalan, lalu reboot:
   ```bash
   # Tambahkan di akhir baris /boot/firmware/cmdline.txt:
   # cgroup_memory=1 cgroup_enable=memory
   sudo reboot
   ```
   Jika UFW aktif di Raspberry Pi, izinkan port Flannel WireGuard dan Kubelet:
   ```bash
   sudo ufw allow 51820/udp && sudo ufw allow 10250/tcp
   sudo ufw allow in on tailscale0 && sudo ufw allow in on flannel-wg
   sudo ufw allow in on cni0 && sudo ufw route allow in on cni0 && sudo ufw route allow out on cni0
   sudo ufw reload
   ```

2. **Instal K3s Server di Server Lab (`iov-server` - Master):**
   Gunakan `--cluster-cidr=10.244.0.0/16` (menghindari bentrok dengan subnet hotspot `10.42.0.0/24`) dan `--flannel-backend=wireguard-native` agar stabil di atas Tailscale:
   ```bash
   curl -sfL https://get.k3s.io | INSTALL_K3S_EXEC="server \
     --flannel-iface=tailscale0 \
     --flannel-backend=wireguard-native \
     --node-ip=100.70.219.10 \
     --cluster-cidr=10.244.0.0/16 \
     --service-cidr=10.245.0.0/16 \
     --write-kubeconfig-mode=644 \
     --disable=traefik" sh -
   ```
   Buat token bootstrap untuk worker dan simpan melalui kanal yang aman. `--ttl 0` mempertahankan token untuk restart agent sampai token dicabut.
   ```bash
   sudo k3s token create --ttl 0 --description 'Edge Fleet ARM64 workers'
   ```

3. **Gabungkan Setiap Worker sebagai K3s Agent:**
   Pada tiap Raspberry Pi, jalankan perintah instalasi dengan IP Tailscale milik Pi tersebut. Untuk worker yang sudah terdaftar di `iov-server`, periksa `systemctl status k3s-agent` dan `sudo journalctl -u k3s-agent -n 50` jika node berstatus `NotReady`.
   ```bash
   NODE_IP=$(tailscale ip -4)
   curl -sfL https://get.k3s.io | \
     K3S_URL=https://100.70.219.10:6443 \
     K3S_TOKEN="<ISI_NODE_TOKEN>" \
     INSTALL_K3S_EXEC="agent --flannel-iface=tailscale0 --node-ip=$NODE_IP" sh -
   ```

4. **Verifikasi Keempat Node:**
   Jalankan di `iov-server`:
   ```bash
   kubectl get nodes -o wide -L kubernetes.io/arch
   ```
   Pastikan `iov-server`, `raspy5`, `raspberrypi-a`, dan `raspberrypi-b` berstatus **`Ready`**.

5. **Impor Image ke Runtime `containerd` K3s:**
   Karena cluster memakai image lokal (`imagePullPolicy: IfNotPresent`), impor image Docker ke K3s di masing-masing node:
   ```bash
   # Di Server Lab (iov-server):
   sudo docker save edge-fleet/fleet-hub:latest edge-fleet/drone-controller:latest | sudo k3s ctr images import -

   # Di Raspberry Pi 5 (raspy5):
   docker save edge-fleet/drone-controller:latest | sudo k3s ctr images import -

   # Ekspor dari containerd di raspy5
   sudo k3s ctr images export --platform linux/arm64 /tmp/drone-controller-arm64.tar \
     docker.io/edge-fleet/drone-controller:latest
   ```
   Salin `/tmp/drone-controller-arm64.tar` ke `raspberrypi-a` dan `raspberrypi-b` melalui SSH. Jalankan pada masing-masing worker baru:
   ```bash
   sudo k3s ctr images import --platform linux/arm64 /tmp/drone-controller-arm64.tar
   sudo k3s ctr images ls | grep 'edge-fleet/drone-controller:latest'
   ```

---

### Bagian C — Deploy Aplikasi & Observasi Digital Twin
1. **Terapkan seluruh manifest YAML:**
   ```bash
   cd ~/k3s-edge-fleet
   kubectl apply -f manifests/
   kubectl -n edge-fleet rollout restart deployment/fleet-hub deployment/drone-controller
   kubectl -n edge-fleet rollout status deployment/fleet-hub
   kubectl -n edge-fleet rollout status deployment/drone-controller
   ```
2. **Pantau status pod lintas node:**
   ```bash
   kubectl get pods -n edge-fleet -o wide
   ```
   Amati bahwa `fleet-hub` berjalan di `iov-server` (`amd64`) dan scheduler menyebarkan replika `drone-controller` ke node yang tersedia. Kolom `READY` harus bernilai `1/1` setelah *readiness probe* `/healthz` berhasil.
3. **Periksa Service yang terbentuk:**
   ```bash
   kubectl get svc -n edge-fleet
   ```
   Harus ada dua Service: `fleet-hub` (`NodePort 30080`, akses eksternal) dan `drone-controller` (`ClusterIP:8081`, alamat internal untuk *health check* dan pemanggilan `/chaos/crash`).
4. **Buka Web Dashboard:**
   Akses **`http://100.70.219.10:30080`** di browser laptop. Amati peta armada drone bergerak secara *real-time* beserta label pod, node, dan arsitektur prosesornya.

5. **Uji DNS dari worker baru:**
   Setelah scaling ke empat replika seperti di Bagian D, pilih satu pod `drone-controller` di `raspberrypi-a` dan satu di `raspberrypi-b` dari hasil `kubectl -n edge-fleet get pods -o wide`. Jalankan untuk masing-masing pod dan periksa bahwa telemetrinya tampil `ACTIVE` di dashboard:
   ```bash
   kubectl -n edge-fleet exec <nama-pod> -- getent ahostsv4 fleet-hub.edge-fleet.svc.cluster.local.
   ```
   Titik di akhir nama DNS membuat resolver pod langsung mencari nama lengkap Service. Jika rute Service atau DNS internal gagal tetapi NodePort bisa dijangkau dari pod, ubah `HUB_URL` di `manifests/02-configmap.yaml` ke `http://100.70.219.10:30080/api/telemetry`. Terapkan ConfigMap dan jalankan ulang rollout `drone-controller` agar pod baru membaca nilai tersebut.

---

### Bagian D — Pengujian Scaling & Zero-Downtime Rolling Update
1. **Horizontal Scaling:**
   Naikkan jumlah replika pengendali drone dari 2 menjadi 4 pod (via CLI atau tombol di dashboard):
   ```bash
   kubectl scale deployment drone-controller --replicas=4 -n edge-fleet
   kubectl get pods -n edge-fleet -o wide
   ```
   Catat penyebaran pod ke node yang tersedia dan pertambahan armada drone di peta.

2. **Rolling Update (`v1 / ECO` $\to$ `v2 / TURBO`):**
   Ubah nilai `APP_VERSION` menjadi `"v2"` dan `FLIGHT_MODE` menjadi `"TURBO"` pada `manifests/02-configmap.yaml`, lalu terapkan:
   ```bash
   kubectl apply -f manifests/02-configmap.yaml
   kubectl rollout restart deployment/drone-controller -n edge-fleet
   kubectl rollout status deployment/drone-controller -n edge-fleet
   ```
   Amati di dashboard bahwa K3s mengganti pod secara bertahap (`maxUnavailable: 0`) sehingga armada tetap beroperasi tanpa *downtime*, dan kecepatan drone meningkat menjadi mode `TURBO`.

---

### Bagian E — Simulasi Chaos Engineering (Self-Healing & Node Failover)
1. **Uji Self-Healing (Kill Pod):**
   Klik tombol **Kill** pada salah satu pod di dashboard (atau jalankan `kubectl delete pod <nama-pod> -n edge-fleet`).
   - Amati status drone sempat berubah merah (`SIGNAL LOST`).
   - Catat nilai **Last RTO (Recovery Time Objective)** di pojok kanan atas dashboard hingga pod pengganti kembali aktif.

2. **Uji Application Crash (`exit 1`):**
   Klik tombol **Crash** pada salah satu pod `drone-controller`, lalu jalankan:
   ```bash
   kubectl get pods -n edge-fleet -w
   ```
   Amati kolom **`RESTARTS`** bertambah otomatis karena `kubelet` me-restart container yang gagal. Nilai **Last RTO** juga ikut terisi: `fleet-hub` menganggap jeda telemetri lebih dari **3 detik** sebagai pemulihan, sehingga skenario *crash* (nama pod tidak berubah) tetap terukur — bukan hanya skenario *kill pod*.

3. **Uji Node Failure & Failover (Matikan Worker Raspy5):**
   Pada Raspberry Pi 5, hentikan layanan `k3s-agent` untuk mensimulasikan edge node terputus/mati listrik:
   ```bash
   sudo systemctl stop k3s-agent
   ```
   Pantau `kubectl get nodes -w` dan panel Node di dashboard hingga `raspy5` berstatus **`NotReady`** ($\approx 40\text{ detik}$), lalu amati bagaimana K3s menjadwalkan ulang pod yang terdampak ke node yang masih sehat. Nyalakan kembali setelah pengujian selesai:
   ```bash
   sudo systemctl start k3s-agent
   ```

---

## PEMBAHASAN & TROUBLESHOOTING LAPANGAN
Dalam implementasi nyata pada perangkat Edge Computing, terdapat tiga temuan teknis penting yang membedakan simulasi lokal dengan deployment multi-node sesungguhnya:

1. **Aktivasi *Memory Cgroup* pada Raspberry Pi OS / Debian ARM64:**
   * **Gejala:** Layanan `k3s-agent` gagal menyala dengan galat `Error: failed to find memory cgroup (v2)`.
   * **Penyebab:** Kernel Raspberry Pi secara bawaan menonaktifkan kontroler memori *cgroup* yang dibutuhkan oleh `kubelet` untuk menegakkan `resources.limits.memory`.
   * **Solusi:** Menambahkan parameter `cgroup_memory=1 cgroup_enable=memory` pada berkas `/boot/firmware/cmdline.txt` lalu melakukan *reboot*.

2. **Bentrok Subnet (*Subnet Collision*) Hotspot Wi-Fi dengan Pod CIDR Bawaan K3s:**
   * **Gejala:** Pod di `raspy5` berstatus `Running`, namun gagal melakukan resolusi DNS ke CoreDNS maupun menghubungi pod di `iov-server`.
   * **Penyebab:** Antarmuka `wlan0` pada `raspy5` mendapatkan IP dari hotspot (`10.42.0.0/24`), yang bertabrakan dengan Pod CIDR bawaan K3s (`10.42.0.0/16`), sehingga paket keluar melalui `wlan0` alih-alih antarmuka *overlay* K3s.
   * **Solusi:** Mengonfigurasi ulang K3s Server menggunakan `--cluster-cidr=10.244.0.0/16` dan `--service-cidr=10.245.0.0/16`.

3. **Firewall UFW, Tunneling Flannel, dan Komunikasi Lintas Tailnet:**
   * **Gejala:** Lalu lintas antar-pod melintasi Tailscale (`tailscale0`) terblokir atau mengalami *timeout*.
   * **Penyebab:** UFW di `raspy5` memblokir port *overlay* dan `kubelet`, serta penggunaan VXLAN di atas interface TUN Tailscale antara dua akun Tailnet berbeda menimbulkan beban enkapsulasi ganda (*double encapsulation*).
   * **Solusi:** Membuka port `51820/udp`, `8472/udp`, dan `10250/tcp` serta mengizinkan routing `cni0`/`flannel-wg` di UFW; mengaktifkan `--flannel-backend=wireguard-native`; serta mengarahkan `HUB_URL` worker ke *NodePort* Tailscale Master (`http://100.70.219.10:30080/api/telemetry`) pada `ConfigMap` `fleet-config` bila DNS internal cluster tidak dapat diandalkan.
   * **Loop Tailscale di atas Flannel:** Jika trafik `tailscale0` melonjak dan `k3s-agent` gagal memperbarui lease, periksa apakah paket transport Tailscale `UDP 41641` muncul di `flannel-wg`. Pada worker demo, aturan `iptables` untuk menolak `INPUT` pada `flannel-wg` dengan port tujuan `41641` dan `OUTPUT` pada `flannel-wg` dengan port sumber `41641` menghentikan loop. Aturan dipasang kembali lewat drop-in systemd `k3s-agent` saat startup. [Laporan Tailscale](https://github.com/tailscale/tailscale/issues/14306)

4. **Pod Gagal Start: `container has runAsNonRoot and image will run as root`**
   * **Gejala:** Pod berstatus `CreateContainerConfigError` setelah manifest diperbarui.
   * **Penyebab:** Manifest kini memaksa `runAsNonRoot: true` dan `readOnlyRootFilesystem: true`, sedangkan image masih dibangun dari `Dockerfile` lama yang menjalankan proses sebagai `root`.
   * **Solusi:** Build ulang image dari `Dockerfile` multi-stage terbaru (yang membuat user `uid 10001` dan memakai `USER 10001:10001`), impor ulang ke containerd, lalu `kubectl rollout restart`. Bila aplikasi membutuhkan direktori tulis sementara, tambahkan `emptyDir` pada `volumeMounts` — bukan dengan mematikan `readOnlyRootFilesystem`.

---

## TUGAS & EVALUASI PRAKTIKUM
1. **Dokumentasi Cluster:** Lampirkan tangkapan layar `kubectl get nodes -o wide`, `kubectl get pods -n edge-fleet -o wide`, serta tampilan Web Dashboard Digital Twin.
2. **Tabel Pengukuran RTO & Resource:**
   Catat hasil pengujian dalam tabel berikut:
   | Skenario Uji | Waktu Pemulihan (RTO) | Perubahan Status Pod / Node | Keterangan |
   | :--- | :--- | :--- | :--- |
   | *Kill Pod* (`kubectl delete pod`) | ... detik | ... | ... |
   | *App Crash* (`/chaos/crash`) | ... detik | ... | ... |
   | *Node Disconnect* (`stop k3s-agent`) | ... detik | ... | ... |
3. **Analisis Perbandingan:** Bandingkan konsumsi RAM dan kompleksitas manajemen antara **Docker Compose (Modul 6–9)** dengan **K3s Cluster (Tugas Besar)**, serta jelaskan kapan K3s layak digunakan di perangkat Edge Computing.

---

## REFERENSI
- Dokumentasi Resmi K3s: https://docs.k3s.io/
- Kubernetes Concepts (Workloads & Services): https://kubernetes.io/docs/concepts/
- K3s Networking over Tailscale: https://docs.k3s.io/networking/basic-network-options
- Rust Axum Web Framework: https://docs.rs/axum/latest/axum/
