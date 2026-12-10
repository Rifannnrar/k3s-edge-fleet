# Edge Fleet — Kelompok 7

## Gambaran proyek

Edge Fleet adalah proyek orkestrasi aplikasi dengan K3s. Studi kasusnya terinspirasi dari perpindahan barang di gudang logistik. Arena 3D memperlihatkan drone virtual bergerak menuju titik tujuan di antara rak, paket, dan zona muat.

Setiap pod `drone-controller` mewakili satu drone virtual. Ketika jumlah replika ditambah, Kubernetes membuat pod baru dan drone tambahan muncul di dashboard. Ketika satu pod dihapus, Kubernetes membuat pengganti untuk memenuhi jumlah replika yang ditetapkan. Dengan begitu, perubahan pada cluster bisa diamati secara visual.

## Arsitektur

| Komponen | Peran |
|---|---|
| `iov-server` (`amd64`) | Menjalankan control plane K3s dan layanan Fleet Hub. Server ini juga dapat menjalankan pod drone. |
| `raspy5` (`arm64`) | Raspberry Pi yang bergabung sebagai worker melalui K3s Agent dan menjalankan pod drone di perangkat edge. |
| Tailscale | Menghubungkan server dan Raspberry Pi dalam jaringan yang dapat digunakan oleh kedua node. |
| `drone-controller` | Aplikasi Rust yang menghasilkan telemetri berupa posisi drone, titik tujuan, mode terbang, dan baterai simulasi. |
| `fleet-hub` | Backend Rust yang menerima telemetri, membaca kondisi node dan pod dari Kubernetes API, serta menyajikan dashboard. |
| Dashboard | Menampilkan arena 3D, jumlah drone aktif, distribusi pod, event, dan kontrol demo. |

Cluster demo menggunakan dua node. Image `drone-controller` tersedia untuk `amd64` dan `arm64`, sehingga Kubernetes dapat menjalankan workload yang sama pada kedua arsitektur. Manifest mengutamakan sebaran pod antar-node ketika memungkinkan. Scheduler menentukan penempatan menggunakan kondisi node yang tersedia.

## Alur data dan kontrol

```text
drone-controller → telemetri → fleet-hub → arena 3D
Kubernetes API   → status    → fleet-hub → tabel node dan pod
Dashboard        → aksi      → fleet-hub → Kubernetes API atau pod drone
```

Fleet Hub menggabungkan dua sumber informasi. Telemetri dari drone menentukan posisi, rute, baterai, dan kondisi sinyal di arena. Kubernetes API menyediakan nama pod, lokasi node, status, dan jumlah restart. Browser mengambil gabungan data tersebut secara berkala melalui `/api/state`.

Deployment menentukan jumlah replika yang diinginkan. Service memberi alamat yang stabil untuk berkomunikasi dengan Fleet Hub. RBAC mengatur izin Fleet Hub untuk membaca kondisi cluster dan menjalankan aksi demo dalam lingkup yang ditentukan.

## Cara membaca dashboard

| Tampilan | Arti |
|---|---|
| `DRN-xxxxx` | ID drone yang diambil dari lima karakter terakhir nama pod. ID yang sama bisa dicocokkan antara arena dan tabel pod. |
| Baterai, misalnya `93%` | Sisa baterai simulasi drone. |
| Titik-titik berwarna | Arah perjalanan drone menuju waypoint kuning. |
| Biru dan hijau | Biru menunjukkan drone dari node `amd64`. Hijau menunjukkan drone dari node `arm64`. |
| Merah atau **Sinyal hilang** | Fleet Hub sudah tidak menerima telemetri drone dalam batas waktu yang dipakai dashboard. |
| **Restart** | Jumlah restart container yang dilaporkan Kubernetes. |
| **Terminating** | Status yang ditampilkan ketika Kubernetes sedang menghentikan dan menghapus pod. |
| **Last RTO** | Estimasi waktu pemulihan dari aksi gangguan sampai telemetri yang dianggap pulih kembali diterima. |

## Scaling, Kill, dan Crash

- **Scale** mengubah target jumlah replika `drone-controller`. Saat target naik dari dua menjadi empat, Kubernetes membuat pod tambahan. Dashboard menampilkan drone baru setelah telemetrinya diterima.
- **Kill** meminta Kubernetes menghapus satu pod. ReplicaSet membuat pod pengganti untuk memenuhi target. Pod pengganti memperoleh nama baru, sehingga ID drone juga berubah.
- **Crash** menghentikan proses drone dalam container. Kubelet menjalankan ulang container pada pod yang sama. Nama pod dan ID drone tetap, sementara kolom **Restart** bertambah.

Saat target empat replika dan satu pod dihapus, arena bisa menunjukkan lima drone aktif sesaat. Pod pengganti sudah mulai mengirim telemetri, sementara data pod lama masih cukup baru untuk terhitung aktif. Target Deployment tetap empat. Untuk melihat proses penggantian, cocokkan nama pod lama yang `Terminating` dengan nama pod baru di tabel. [Dokumentasi Kubernetes Deployment](https://kubernetes.io/docs/concepts/workloads/controllers/deployment/)

## Yang didemonstrasikan proyek

Edge Fleet menunjukkan penempatan workload lintas arsitektur, scaling aplikasi, dan pemulihan saat pod atau container mengalami gangguan. Gudang 3D membantu memperlihatkan dampaknya secara langsung. Rak, paket, dan zona muat adalah bagian dari visualisasi. Drone mengikuti waypoint simulasi dan proyek belum memodelkan proses pengambilan atau pengantaran paket.

Dashboard Edge Fleet (alamat dibagikan terpisah saat demonstrasi)
