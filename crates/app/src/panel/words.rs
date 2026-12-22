//! Turkish names and explanations of the settings.

use sekans_config::{BladeMotion, Field, Look, SpawnRule, SqueezeEffect, Timbre, limits};

/// Name of the setting. The same as in the messages of `validate`, except for technical words.
pub fn label(field: Field) -> &'static str {
    match field {
        Field::Seed => "Şans numarası",
        _ => field.label(),
    }
}

/// One plain sentence for the tooltip.
pub fn help(field: Field) -> &'static str {
    match field {
        // Never shown: these group other settings or are filled in by the application.
        Field::SchemaVersion
        | Field::AppVersion
        | Field::BallMultiplier
        | Field::Texts
        | Field::Sound => "",
        Field::Mode => "Videoda oynanan oyun; şimdilik yalnızca Top Katlama var.",
        Field::Seed => {
            "Aynı numara ve aynı ayarlar hep aynı videoyu verir; numara değişince toplar başka \
             yollar izler."
        }
        Field::InitialBalls => "Oyun başladığında çemberin içinde bulunan top sayısı.",
        Field::Goal => "Top sayısı buna ulaşınca final başlar.",
        Field::MaxBalls => "Ekrandaki top sayısı bunu hiç geçmez.",
        Field::SpawnRule => "Çembere çarpan topun kaç yeni top doğuracağını belirler.",
        Field::BallRadius => {
            "Topun ortasından kenarına uzaklığı; toplar oyun boyunca bu boyutta kalır (videonun \
             eni 1080 px)."
        }
        Field::Gravity => {
            "Topları aşağı çeken güç: 0 iken havada süzülürler, 900 doğal durur, 3000 çok ağırdır."
        }
        Field::Bounce => {
            "Topun çarptıktan sonra hızının ne kadarını koruduğu: %100 iken hiç yavaşlamaz."
        }
        Field::MaxSpeed => "Hiçbir top bir saniyede bundan fazla yol almaz.",
        Field::MinImpactSpeed => {
            "Bundan yavaş çarpmalar yeni top doğurmaz; böylece kenara yaslanan top durmadan \
             çoğalmaz."
        }
        Field::BallCooldown => "Yeni top doğuran bir topun yeniden doğurabilmesi için geçen süre.",
        Field::BladeMotion => "Çemberin içindeki kolların nasıl hareket ettiği.",
        Field::BladeCount => "Ortadan çıkan kolların sayısı; 0 seçilirse kol olmaz.",
        Field::BladeSpeed => {
            "Kolların bir dakikada attığı tur; eksi değerler ters yöne döndürür, 0 durdurur."
        }
        Field::BladeLength => {
            "Kolların boyu; toplar ucundan geçebilsin diye en uzun hâli top boyutuna bağlıdır."
        }
        Field::BladeThickness => "Kolların kalınlığı.",
        Field::SqueezeDuration => "Kolların bir kez kapanıp yeniden açılması için geçen süre.",
        Field::SqueezeEffect => "Kolların arasında sıkışan topların nasıl göründüğü.",
        Field::TimeLimit => "Hedefe ulaşılamazsa oyun bu sürenin sonunda biter.",
        Field::Look => "Videonun çizim tarzı; oyunun gidişini değiştirmez.",
        Field::Title => "Videonun üstündeki büyük sarı yazı.",
        Field::Subtitle => "Üst başlığın altındaki küçük beyaz yazı.",
        Field::CounterLabel => "Top sayısının önünde duran söz.",
        Field::GoalReached => "Hedefe ulaşılınca finalde çıkan yazı.",
        Field::TimeUp => "Süre hedefe ulaşılamadan bitince finalde çıkan yazı.",
        Field::Timbre => "Toplar çarptıkça çalan çalgının sesi.",
        Field::Volume => "Videodaki sesin yüksekliği; %0 sessizdir.",
        Field::HitVolume => "Topların çarpma seslerinin yüksekliği.",
        Field::MilestoneVolume => "Yuvarlak sayılara ulaşınca çalan seslerin yüksekliği.",
        Field::FinaleVolume => "Finalde çalan seslerin yüksekliği.",
        Field::BurstCondition => "Finalde topların ne zaman dışarı patlayacağı.",
        Field::PressDirection => "Pres plakalarının nereden geldiği.",
    }
}

/// An option the user can pick: its name and one sentence below it.
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn name(self) -> &'static str;
    fn describe(self) -> String;
}

impl Choice for SpawnRule {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::PlusOne => "+1",
            Self::PlusTwo => "+2",
            Self::PlusThree => "+3",
            Self::DoubleTotal => "Toplam x2",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::PlusOne => "Her çarpma 1 yeni top ekler.".to_owned(),
            Self::PlusTwo => "Her çarpma 2 yeni top ekler.".to_owned(),
            Self::PlusThree => "Her çarpma 3 yeni top ekler.".to_owned(),
            Self::DoubleTotal => format!(
                "Çarpma ekrandaki bütün topları ikiye katlar; iki katlama arasında en az {} \
                 saniye geçer.",
                limits::MIN_DOUBLE_COOLDOWN
            ),
        }
    }
}

impl Choice for BladeMotion {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::Spin => "Döner",
            Self::Opposed => "Karşılıklı",
            Self::Scissors => "Makas",
            Self::Press => "Pres",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Spin => "Kollar ortadaki göbeğin etrafında döner ve topları savurur.",
            Self::Opposed => {
                "Ortadan çıkan iki kol ters yönlere döner ve her buluşmada birleşir; arada sıkışan \
                 toptan 2 yeni top doğar."
            }
            Self::Scissors => {
                "Ortadan çıkan iki kol kapanıp açılır; arada sıkışan toptan 2 yeni top doğar."
            }
            Self::Press => {
                "Sağdan ve soldan iki düz kol ortada buluşup açılır; arada sıkışan toptan 2 yeni \
                 top doğar."
            }
        }
        .to_owned()
    }
}

impl Choice for SqueezeEffect {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::Squash => "Ezilme",
            Self::Swell => "Şişme",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Squash => "Sıkışan top ezilip parlar; kollar açılınca toplar büyüyerek fışkırır.",
            Self::Swell => "Sıkışan top balon gibi şişer, sonra patlayıp 3 topa bölünür.",
        }
        .to_owned()
    }
}

impl Choice for Look {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::Neon => "Neon",
            Self::Normal => "Normal",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Neon => "Karanlıkta yanan neon tüpler gibi parlar.",
            Self::Normal => "Parlama yok; temiz, düz renkler ve net kenarlar.",
        }
        .to_owned()
    }
}

impl Choice for Timbre {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::Marimba => "Marimba",
            Self::Glass => "Cam/Çan",
            Self::NeonPluck => "Neon Pluck",
            Self::Kalimba => "Kalimba",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Marimba => "Tahta tuşlu, yumuşak ve sıcak.",
            Self::Glass => "Cama vurmuş gibi parlak, çınlayan.",
            Self::NeonPluck => "Elektronik, kısa ve canlı.",
            Self::Kalimba => "Parmak piyanosu gibi sakin ve tatlı.",
        }
        .to_owned()
    }
}
