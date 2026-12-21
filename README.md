<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/sekans-logo-koyu-zemin.svg">
    <img src="assets/brand/sekans-logo-acik-zemin.svg" alt="Sekans" width="420">
  </picture>
</h1>

**Sekans**, fizik simülasyonlarından paylaşıma hazır dikey video (Shorts, Reels, TikTok) üreten Windows masaüstü uygulaması. Rust ile yazılıyor, internet gerektirmeden bilgisayarında çalışıyor.

Oyun modunu seç, ayarları değiştir, canlı önizle, **Video Üret**'e bas ve 1080x1920, 60 FPS, sesli MP4 al. Hedef bu.

> [!IMPORTANT]
> **Proje geliştirmenin başında (Aşama 0 tamamlandı, ilk oyun yapılıyor).** Oyun ve video üretimi henüz uygulamada yok, şimdiye kadar temel parçalar kuruldu ve denendi. Güncel durum için [yol haritasına](#yol-haritası) bak.

<p align="center">
  <img src="assets/readme/taslak-arayuz.svg" alt="Uygulama arayüzünün tasarım taslağı: solda ayarlar, sağda dikey önizleme, altta Video Üret düğmesi" width="860">
  <br>
  <em>Hedeflenen arayüz. Tasarım taslağıdır, ekran görüntüsü değildir.</em>
</p>

## İçindekiler

- [Yol haritası](#yol-haritası)
- [Top Katlama: ilk oyun](#top-katlama-ilk-oyun)
- [Planlanan özellikler](#planlanan-özellikler)
- [Kurulum ve çalıştırma](#kurulum-ve-çalıştırma)
- [Nasıl çalışıyor?](#nasıl-çalışıyor)
- [Proje yapısı](#proje-yapısı)
- [Geliştirme sistemi: yapay zekâ ajanları](#geliştirme-sistemi-yapay-zekâ-ajanları)
- [Lisans](#lisans)

## Yol haritası

| Aşama | İçerik | Durum |
|---|---|---|
| 0 | İskelet ve risk denemeleri | ✅ Tamamlandı |
| 1 | Top Katlama ve ilk MP4 | 🔨 Yapılıyor |
| 2 | Basit video düzenleyici: kesme, birleştirme, yazı, müzik | Planlandı |
| 3 | Üretim araçları: sonuç avcısı, özel toplar, temalar, toplu üretim | Planlandı |
| 4 | Bölge savaşı, silahlı toplar, taş-kağıt-makas, bayrak yarışı, sarkaçlar | Planlandı |
| 5 | Marble yarışı, Plinko, labirent, domino, kule yıkma ve deneysel modlar | Planlandı |
| 6 | Türkçe seslendirme ve paylaşım paketi | Planlandı |

**Şu anki hali**

<p align="center">
  <img src="assets/readme/uygulama-penceresi.png" alt="Sekans penceresi: solda logo, sağda dikey önizlemede renkli dairelerden oluşan test karesi" width="720">
  <br>
  <em>Gerçek ekran görüntüsü. Önizlemede şimdilik ekran kartında çizilen bir test karesi var.</em>
</p>

**Aşama 0 ayrıntısı**

- [x] Depo ve çalışma düzeni
- [x] Rust workspace, 7 parça ve boş pencere
- [x] Ekran dışı çizim denemesi: PNG kaydı ve arayüzde gösterim
- [x] FFmpeg denemesi: 120 kareden MP4 ve AMD kodlayıcı testi
- [x] Sekans markası: uygulama adı, logo ve simge
- [x] Ses denemesi: marimba, cam/çan, neon pluck ve kalimba tınıları

## Top Katlama: ilk oyun

<img src="assets/readme/taslak-kare.svg" alt="Top Katlama video karesinin tasarım taslağı: beyaz çember, dönen mavi kanatlar ve renkli toplar" width="250" align="right">

Beyaz bir çemberin içinde kanatlar döner. Oyun tek topla başlar ve dış duvara her geçerli çarpma yeni toplar ekler. Soru basit: süre bitmeden 1000 topa ulaşabilir mi?

- **Çoğalma kuralı:** çarpma başına +1, +2, +3 ya da ekrandaki toplamı ikiye katlama
- **Yerçekimi ve kanatlar:** yerçekimi topları aşağı çeker, dönen kanatlar yukarı savurur
- **Sabit top boyutu:** boyutu sen seçersin, uygulama o boyutta kaç topun sığdığını söyler
- **Kol hareketi:** dönen kollar ya da topları sıkıştırıp çoğaltan makas ve pres
- **Final:** ağır çekim, topların dışarı patlaması ve sonuç yazısı
- **Neon görünüm:** çember, kanatlar ve toplar yanan neon tüpler gibi parlar
- **Ses:** çarpmalar uyumlu notalar çalar, top sayısı arttıkça nota yükselir

Top sayısı ve boyutu, hedef, yerçekimi, zıplama, kol sayısı ve uzunluğu, dönüş hızı ve süre gibi değerlerin hepsi ayarlanabilir olacak.

*Yandaki görsel tasarım taslağıdır.*

<br clear="both">

## Planlanan özellikler

| Konu | Hedef |
|---|---|
| Çıktı | 1080x1920, 60 FPS, H.264 + AAC, MP4 |
| Önizleme | Videoyla aynı çizim kodunu kullanır, sonuç birebir aynıdır |
| Tekrarlanabilirlik | Aynı sürüm + aynı ayar + aynı seed = aynı video |
| Kodlama | AMD ekran kartıyla hızlı kodlama, çalışmazsa otomatik olarak işlemciyle |
| Şablonlar | Klasik 6 Kol, Hızlı Kaos, Sakin Neon, Kanatsız, 1000 Top |
| Güvenli alan | Uygulama düğmelerinin kapatacağı bölgeleri önizlemede gösterir |
| Replik dosyası | Her videonun yanına ekran yazılarını ve zamanlarını listeleyen metin dosyası |
| Gizlilik | Hesap, bulut ve telemetri yok, her şey yerel |

## Kurulum ve çalıştırma

Henüz hazır bir `.exe` yayımlanmadı. Denemek için kaynaktan derlemek gerekiyor.

**Gerekenler:** Windows 10/11 (64 bit), Rust 1.100 veya üstü, Visual Studio Build Tools ve FFmpeg. FFmpeg, video üretimi eklendiğinde gerekecek.

1. Araçları PowerShell'de kur:

   ```powershell
   winget install Git.Git
   winget install Rustlang.Rustup
   winget install Gyan.FFmpeg
   winget install Microsoft.VisualStudio.2022.BuildTools
   ```

   Visual Studio Installer açılınca **C++ ile masaüstü geliştirme** iş yükünü seç, sonra terminali kapatıp yeniden aç.

2. Projeyi indir ve çalıştır:

   ```powershell
   git clone https://github.com/ErhanAyvaci/sekans-video-editor.git
   cd sekans-video-editor
   cargo run --release -p sekans-app
   ```

İlk derleme birkaç dakika sürebilir.

## Nasıl çalışıyor?

Simülasyon, çizim ve ses birbirinden ayrıdır. Simülasyon yalnızca iki şey üretir: o anki sahnenin durumu ve çarpma gibi olayların listesi. Çizim ilkini, ses ikincisini kullanır.

```mermaid
flowchart LR
    A[Ayarlar + seed] --> B[Simülasyon]
    B -->|sahne durumu| C[Çizim<br>1080x1920]
    B -->|çarpma, doğum, final| D[Ses sentezi]
    C --> E[Canlı önizleme]
    C -->|kareler| F[FFmpeg]
    D -->|WAV| F
    F --> G[MP4]
```

**Temel kararlar**

- **Sabit adımlı fizik:** Simülasyon saniyede 240 veya 480 adımla ilerler, bilgisayarın hızından etkilenmez. Önizleme yavaşlarsa çizim atlanır, fizik adımı atlanmaz.
- **Kendi fizik çözücümüz:** Top Katlama'da yalnızca daireler ve kanatlar var. Çemberin içi doğrudan formülle hesaplandığı için topların duvardan sızması önlenir.
- **Tek çizim hattı:** Önizleme de video da aynı ekran dışı görüntüden beslenir.
- **FFmpeg ayrı süreçtir:** Kareler ona doğrudan aktarılır, diske binlerce resim yazılmaz.

| Alan | Teknoloji |
|---|---|
| Dil | Rust (2024 edition) |
| Arayüz | eframe / egui |
| Çizim | wgpu |
| Ses | Kodla üretilen notalar, dış ses dosyası yok |
| Video | FFmpeg |

## Proje yapısı

```text
sekans-video-editor/
├─ assets/        marka dosyaları, fontlar ve README görselleri
├─ presets/       hazır şablonlar (JSON)
└─ crates/
   ├─ config/     ayarlar, doğrulama, şablonlar
   ├─ sim/        fizik ve oyun modları
   ├─ render/     wgpu ile çizim
   ├─ audio/      nota sentezi ve miksaj
   ├─ export/     simülasyon + çizim + ses -> MP4
   ├─ app/        masaüstü arayüzü
   └─ cli/        arayüzsüz test ve toplu üretim
```

Bağımlılıklar tek yönlüdür. Ok, kullanılan parçayı gösterir:

```text
config <- sim <- render, audio <- export <- app, cli
```

Bu düzen sayesinde yeni bir oyun eklerken ses ve video üretimi kodunun değişmemesi hedefleniyor.

**Kod kontrolleri**

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -q
```

## Geliştirme sistemi: yapay zekâ ajanları

Bu projenin kodu [Claude Code](https://claude.com/claude-code) ile, uzmanlaşmış yapay zekâ ajanlarından oluşan küçük bir ekip tarafından yazılıyor. Ne yapılacağına ve bir aşamanın bittiğine insan karar veriyor.

```mermaid
flowchart TD
    U[Proje sahibi] -->|hedef ve onay| Y[Yönetici ajan]
    Y -->|görev + kabul ölçütleri| K[Uzman ajan]
    K -->|kısa rapor| Y
    Y -->|denetle| R[Denetçi ajan]
    R -->|KALDI: bulgular| Y
    R -->|GEÇTİ| C[Commit ve push]
    C -->|sıradaki görev| Y
```

| Ajan | Sorumluluğu |
|---|---|
| Yönetici | Görevleri dağıtır, durumu takip eder, commit atar. Özellik kodu yazmaz. |
| `sim-engineer` | Fizik, oyun kuralları ve ayar şeması |
| `render-engineer` | Çizim, shader, parlama ve yazı |
| `media-engineer` | Ses sentezi, FFmpeg ve MP4 üretimi |
| `ui-engineer` | Masaüstü arayüzü, önizleme ve şablonlar |
| `reviewer` | Biten işi bağımsız denetler, kod değiştirmez |

**Kurallar**

1. Her görevin önceden yazılmış, ölçülebilir kabul ölçütleri vardır.
2. Kodu yazan ajan kendi işini onaylayamaz. Denetçi, rapora güvenmeden ölçütleri kendisi çalıştırır.
3. Çalıştırılamayan kontrol "geçti" sayılmaz, kullanıcı doğrulaması bekleyenler listesine girer.
4. Aynı anda en fazla iki ajan kod yazar ve farklı parçalar üzerinde çalışır.
5. Aynı sorun üç denemede çözülmezse iş durur ve proje sahibine sorulur.
6. Bir aşama bitmeden sonrakine geçilmez. Riskli konular önce küçük bir denemeyle sınanır.

## Lisans

Henüz bir lisans seçilmedi. Lisans eklenene kadar tüm hakları saklıdır. Sekans adı ve logosu da buna dahildir.
