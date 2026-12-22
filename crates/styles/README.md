# Kol tarzları

Her tarz tek dosyadır: adı, ayarları, hareketi ve çizim parçaları orada durur. Ayar doğrulama, dosya okuma, panel, "Rastgele", simülasyon ve testler yeni tarzı listeden kendileri bulur.

## Yeni tarz eklemek

1. `src/<ad>.rs` dosyasını yaz: bir `STYLE` ve `Motion` uygulayan bir tür. En kısa örnek `src/spin.rs`, top sıkıştıran örnek `src/scissors.rs`.
2. `src/lib.rs` içindeki `styles! { ... }` listesine adını ekle (tek satır).
3. `rustfmt --edition 2024 crates/styles/src/*.rs` (listedeki dosyaları `cargo fmt` bulamaz; bir test bunu denetler), sonra `cargo test -p sekans-styles -p sekans-config -p sekans-sim`.

## Kurallar

- Her şey yalnız zamandan hesaplanır: rastgelelik, saat, dosya, ekran kartı yok.
- Kollar yumuşak hareket eder, çemberin içinde kalır, ucundan top geçer. Uzunluk için `common::length` bunu sağlar.
- `id` değerleri ayar dosyalarına yazılır; sonradan değiştirilmez.
- Bir ayar yalnız kendinden önceki ayarlara bağlı olabilir. Neye bağlıysa `follows` içinde yazar.
- Kollar top sıkıştırıyorsa `squeezes: true` ve `mouths`: kapanınca genişlik 0 veya altı olmalı.
- `ball_cooldown`: tarza uygun top bekleme süresi. Öbür başlangıç değerleriyle birlikte video yaklaşık 40 saniye sürmeli; sıkıştıran tarzlarda uzun olur.
- Uzun sürede kollar yavaşlamaz, açık bekler (`common::phase`, en çok 2,5 saniyelik hareket).
- `covered`: kolların ve öbür katı parçaların çemberde kapladığı pay. Sığan top sayısı bundan hesaplanır; kollar ortadan çıkıyorsa `common::covered_by_arms` yeter.
- `parts` yazılmazsa kollar neon tüp olarak çizilir. Yeni malzeme gerekiyorsa o ayrı bir çizim işidir.
