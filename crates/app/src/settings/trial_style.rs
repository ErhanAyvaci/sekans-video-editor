//! A style that is not part of the application. Whatever the interface shows for it also works for
//! styles that are added later.

use sekans_config::styles::{BALL_RADIUS, Choice, Kind, Most, Setting, Style, Value};

const fn way(id: &'static str, name: &'static str) -> Choice {
    Choice {
        id,
        name,
        description: "Denemenin bir yolu.",
    }
}

pub static TRIAL: Style = Style {
    id: "trial",
    name: "Deneme tarzı",
    description: "Yalnız testlerde bulunan bir tarz.",
    settings: &[
        Setting {
            lively: &[Value::Count(2), Value::Count(9)],
            ..Setting::new(
                "teeth",
                "Diş sayısı",
                "Dişlerin sayısı.",
                Kind::Count(0..=30),
                |_| Value::Count(4),
            )
        },
        Setting {
            // More than are shown at once.
            lively: &[Value::Choice("b"), Value::Choice("e")],
            ..Setting::new(
                "way",
                "Deneme yolu",
                "Denemenin yolu.",
                Kind::Choice(&[
                    way("a", "Birinci yol"),
                    way("b", "İkinci yol"),
                    way("c", "Üçüncü yol"),
                    way("d", "Dördüncü yol"),
                    way("e", "Beşinci yol"),
                ]),
                |_| Value::Choice("a"),
            )
        },
        Setting {
            used: |situation| situation.count("teeth") > 0,
            follows: &["way"],
            ..Setting::new(
                "angle",
                "Dişlerin ortaya göre eğimi",
                "Dişlerin eğimi.",
                Kind::Number(0.0..=90.0, "derece"),
                |situation| {
                    Value::Number(if situation.choice("way") == "a" {
                        30.0
                    } else {
                        45.0
                    })
                },
            )
        },
        Setting {
            follows: &[BALL_RADIUS],
            most: Some(|situation| Most {
                value: 200.5 - situation.ball_radius,
                reason: "dişler çembere değer.".to_owned(),
            }),
            ..Setting::new(
                "reach",
                "Diş boyu",
                "Dişlerin boyu.",
                Kind::Number(20.0..=300.0, "px"),
                |situation| Value::Number(150.0 - situation.ball_radius),
            )
        },
    ],
    squeezes: true,
    ball_cooldown: 1.5,
    covered: |_| 0.3,
    motion: |_| unreachable!("only for the settings"),
};
