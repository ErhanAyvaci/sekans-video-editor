//! Turkish names and explanations of the settings.

use sekans_config::{BurstCondition, Field, Look, SpawnRule, SqueezeEffect, Timbre, limits};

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
        | Field::Arms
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
        Field::ArmStyle => "Kolların tarzı; her tarzın kendi ayarları hemen altında çıkar.",
        Field::ArmSetting(setting) => setting.description,
        Field::SqueezeEffect => "Kolların arasında sıkışan topların nasıl göründüğü.",
        Field::TimeLimit => "Hedefe ulaşılamazsa oyun bu sürenin sonunda biter.",
        Field::Look => "Videonun çizim tarzı; oyunun gidişini değiştirmez.",
        Field::Title => "Videonun üstündeki büyük sarı yazı.",
        Field::Subtitle => "Üst başlığın altındaki küçük beyaz yazı.",
        Field::CounterLabel => "Top sayısının önünde duran söz.",
        Field::GoalReached => "Hedefe ulaşılınca finalde çıkan yazı.",
        Field::TimeUp => "Süre hedefe ulaşılamadan bitince finalde çıkan yazı.",
        Field::Timbre => "Toplar çarptıkça çalan çalgının sesi.",
        Field::Volume => "Videodaki bütün seslerin yüksekliği; %0 sessizdir.",
        Field::HitVolume => "Topların çarpma seslerini kısar; %0 iken duyulmazlar.",
        Field::MilestoneVolume => {
            "Hedefe giderken 100, 250, 500 gibi sayılara ulaşınca çalan sesleri kısar."
        }
        Field::FinaleVolume => "Finalde çalan ezgiyi ve patlama sesini kısar.",
        Field::BurstCondition => "Finalde topların çemberden dışarı ne zaman patlayacağı.",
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

impl Choice for BurstCondition {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::CircleFull => "Çember dolunca",
            Self::GoalReached => "Hedefe ulaşınca",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::CircleFull => {
                "Çember ağzına kadar dolarsa toplar patlar; dolmazsa video sakin biter."
            }
            Self::GoalReached => {
                "Top sayısı hedefe ulaşırsa toplar patlar; ulaşmazsa video sakin biter."
            }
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
            Self::Candy => "Şeker",
            Self::Glass => "Cam",
            Self::Metal => "Metal",
            Self::Retro => "Retro",
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Neon => "Karanlıkta yanan neon tüpler gibi parlar.",
            Self::Normal => "Parlama yok; temiz, düz renkler ve net kenarlar.",
            Self::Candy => "Açık pastel zeminde parlak şekerlemeler ve çizgili kollar.",
            Self::Glass => "Koyu, sakin suda saydam cam bilyeler.",
            Self::Metal => "Bakır vurgulu, parlatılmış metal toplar ve kollar.",
            Self::Retro => "Eski atari salonu: iri pikseller, mor, turuncu ve camgöbeği.",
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
