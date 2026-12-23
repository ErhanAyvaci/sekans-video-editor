# Sekans kullanım kılavuzu

Sekans, topların çoğaldığı bir fizik oyunundan sesli ve dikey video (1080x1920, 60 FPS, MP4) üretir. Bu oyunları kendi videoların, yazılar ve müzikle birleştirebilirsin. İnternet gerekmez.

## İlk açılış

1. **FFmpeg'i kur.** Videoyu dosyaya bu ücretsiz program yazar, bir kez kurman yeterli. PowerShell'i aç, şunu yaz ve Enter'a bas:

   ```powershell
   winget install Gyan.FFmpeg
   ```

2. `sekans.exe` dosyasına çift tıkla. Kurulum yok, dosyayı istediğin klasöre koyabilirsin.
3. Windows "Bilgisayarınızı koruduk" derse **Ek bilgi**, sonra **Yine de çalıştır** seç. Program imzalı olmadığı için sorar.

Gerekenler: 64 bit Windows 10 veya 11 ve güncel sürücülü bir ekran kartı.

## İlk videon

1. **Şablonlar**'a bas ve birini **Yükle**.
2. Sağdaki önizlemeyi izle. Boşluk tuşu durdurur ve sürdürür, **Baştan** en başa döner. Sesi duymak için **Önizleme sesi**'ni işaretle.
3. Her video için bir kez **Yeni numara**'ya bas, yoksa aynı şablon hep aynı videoyu verir. Beğenmediğinde yine bas: ayarlar aynı kalır, oyun başka türlü gelişir.
4. **Video üret**'e bas. Bitince **Videoyu aç** veya **Klasörü göster**.

Videolar, Windows'un **Videolar\Sekans** klasörüne kaydedilir. Her videonun yanında iki dosya daha olur:

- `.json`: o videonun bütün ayarları.
- `_replikler.txt`: ekrandaki yazılar ve zamanları.

## Hazır şablonlar

Hepsi yaklaşık 40 saniye sürer ve patlamayla biter.

| Şablon | Ne olur? |
|---|---|
| Klasik 6 Kol | Altı kol döner, her çarpma bir top ekler |
| Hızlı Kaos | Sekiz hızlı kol, küçük ve çok sayıda top |
| Sakin Neon | Üç yavaş kol, düşük yerçekimi |
| Kolsuz | Yalnız çember ve zıplayan toplar |
| 1000 Top | Pres topları ezip çoğaltır |

Kendi ayarını saklamak için **Şablon kaydet**'e bas. Kendi şablonların listenin başında durur.

## Ayarlar

- **Rastgele**, oyunu değiştirir ve patlamayla biten bir ayar seçer. Videoların çoğu 30-45 saniye sürer.
- **Geri al** son değişikliği geri alır, **Varsayılana dön** her şeyi ilk hâline getirir.
- Kırmızı bir uyarı görürsen yanındaki düğme sorunu tek tıkla düzeltir.
- **Görünüm** bölümünden videonun havasını seçersin: Neon, Normal, Şeker, Cam, Metal veya Retro. Oyunun kendisi değişmez, aynı şans numarası aynı oyunu verir.
- Kol tarzını değiştirince kolların ayarları o tarza uygun değerlerle gelir.

**Video çok kısa veya çok uzunsa:**

| İstediğin | Yapılacak |
|---|---|
| Daha uzun video | Top bekleme süresini artır, hedefi yükselt ya da çoğalma kuralını +1 yap |
| Daha kısa video | Top bekleme süresini azalt ya da hedefi düşür |
| Sonda patlama | Hedefi, çemberi dolduracak kadar yüksek tut. Uygulama yetmediğinde uyarır |

Hedefe süre sınırından önce ulaşılmazsa oyun patlamadan biter. O zaman süre sınırını artır.

## Birçok videoyu sıraya koyma

**Sıraya ekle** ile videoları arka arkaya ürettirebilirsin; bilgisayarın başında beklemen gerekmez.

1. "Üret" ekranında **Sıraya ekle**'ye bas. Yalnız bu oyunu ya da aynı ayarların 5 veya 10 farklı şans numarasını ekleyebilirsin. "Düzenle" ekranında projeni ekler.
2. Üretim kendiliğinden başlar. **Sıra** düğmesi listeyi açar: bekleyenlerin yerini değiştirebilir, silebilir, **Duraklat** diyebilirsin.
3. Bir video üretilemezse nedeni listede yazar ve sıradakine geçilir.

Sıraya eklenen video o anki ayarları kullanır, sonradan değiştirdiklerin onu etkilemez. Üretim sürerken bilgisayar kendiliğinden uykuya geçmez. Uygulamayı kapatırsan bekleyenler üretilmez, bu yüzden önce sorar.

## Videoyu düzenleme

Üstteki **Düzenle** ekranında oyunları ve kendi videolarını arka arkaya dizer, üzerlerine yazı, müzik ve konuşma koyarsın. Asıl dosyaların değişmez.

1. **Oyunu ekle**, "Üret" ekranındaki oyunu o anki ayarlarıyla sona ekler. **Video ekle** bilgisayarındaki bir videoyu ekler (MP4, MOV, MKV, WEBM).
2. **Müzik ekle**, **Ses kaydı ekle** ve **Yazı ekle** imlecin olduğu yere koyar. Önce imleci istediğin ana götür. Pencere darsa bu düğmeler **Ekle** menüsünün içindedir.
3. Yeni eklenen klip için "Önizleme hazırlanıyor" yazar. Beklerken düzenlemeye devam edebilirsin.
4. Boşluk tuşuyla izle, **Video üret**'e bas. Dosyanın adı `duzenleme` ile başlar ve aynı **Videolar\Sekans** klasörüne kaydedilir.

| İstediğin | Yapılacak |
|---|---|
| Klibi kısaltmak | Çizelgede kenarından çek |
| Ortadan bir yeri çıkarmak | İmleci başına götürüp **Böl**, sonuna götürüp yine **Böl**, aradaki parçayı seçip **Delete** |
| Sırayı değiştirmek | Klibi sürükle |
| Hızlandırmak, yavaşlatmak | Klibe tıkla, soldan **Hız** seç (0,25x-4x) |
| Finali yavaş tekrar göstermek | Oyun klibine tıkla, **Final tekrarı ekle** |
| Yatay videoda görünen yeri seçmek | Klibe tıkla, **Kırpma** bölümünde **Yatay orta**'yı değiştir |
| Yazının yerini değiştirmek | Önizlemede yazıyı fareyle tutup sürükle; ortaya yaklaşınca kendiliğinden hizalanır, **Esc** eski yerine döndürür |
| Yazının arkasına kutu koymak | Yazıya tıkla, **Biçim**'in altındaki **Kutu**'yu işaretle; neon yazıda da olur |
| Müziği kısmak, yavaşça bitirmek | Müziğe tıkla, **Düzey** ve **Kısılma** |

Bütün değişiklikler **Geri al** ile dönülebilir. Projen kendiliğinden kaydedilir, eskileri **Projeler**'den açarsın.

- **Müzik ve telif:** Başkasının müziğini izinsiz kullanırsan video kaldırılabilir veya sesi kapatılabilir. Telifsiz ya da izinli müzik seç.
- **Konuşma:** Ses kaydına tıklayıp **Konuşulan metin**'i yazarsan replik dosyasına da girer.
- **Dosyaların yerini değiştirme:** Proje, videolarını ve müziklerini bulundukları yerden okur. Taşıdıysan **Dosyayı bul** ile yeni yerini göster.

## Sorun olursa

| Sorun | Çözüm |
|---|---|
| "FFmpeg bulunamadı" | Yukarıdaki komutla kur, sonra Sekans'ı kapatıp yeniden aç |
| Önizleme takılıyor | Çok fazla top var. Videoyu etkilemez, o yine akıcı olur |
| Video üretilemedi | Ekrandaki açıklamayı oku. **Ayrıntıyı kopyala** ile hatayı saklayabilirsin |

Ayarların, şablonların ve projelerin `%APPDATA%\Sekans` klasöründe durur. Bilgisayar değiştirirken bu klasörü de kopyala. Projelere eklediğin video ve müzik dosyaları bunun içinde değildir, onları ayrıca taşı.

Önizleme için hazırlanan kopyalar `%LOCALAPPDATA%\Sekans\onbellek` klasöründedir ve yaklaşık 10 GB'ta sınırlanır. Sekans kapalıyken silebilirsin, gerekince yeniden hazırlanır.
