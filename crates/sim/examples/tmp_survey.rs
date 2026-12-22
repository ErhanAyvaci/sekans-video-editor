use sekans_config::*;
use sekans_sim::*;
// motion length seeds rule T
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let motion = match a[0].as_str() { "spin" => BladeMotion::Spin, "opposed" => BladeMotion::Opposed, "scissors" => BladeMotion::Scissors, _ => BladeMotion::Press };
    let r: f32 = a[4].parse().unwrap();
    let length: f32 = match a[1].as_str() { "d" => limits::default_blade_length(motion, r), "l" => limits::longest_blade(motion, r), x => x.parse().unwrap() };
    for seed in 1..=a[2].parse::<u64>().unwrap() {
        let mut config = ProjectConfig { seed, ..Default::default() };
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.blade_motion = motion; game.blade_length = length; game.squeeze_duration = a[3].parse().unwrap();
        game.ball_radius = r;
        let cap = limits::ball_capacity(r).min(5000);
        if cap < 1000 { game.goal = cap*9/10; game.max_balls = cap; } 
        if a.len() > 5 { game.initial_balls = 50; game.goal = cap; game.max_balls = cap; game.spawn_rule = SpawnRule::PlusThree; }
        let mut s = Simulation::from_config(&config).unwrap();
        let mut e = Vec::new();
        let mut snap = Snapshot::default();
        let mut line = String::new();
        let (mut held_max, mut over_max, mut over_sum, mut o30) = (0, 0, 0, 0);
        let t0 = std::time::Instant::now();
        let mut running = std::time::Duration::ZERO;
        while !s.is_finished() {
            s.snapshot(&mut snap);
            if s.frame() % 180 == 0 { line += &format!("{:5}", snap.count); }
            if snap.finale.is_none() {
                held_max = held_max.max(snap.balls.iter().filter(|b| b.scale == 0.0).count());
                let act: Vec<[f32;2]> = snap.balls.iter().filter(|b| b.scale > 0.0 && b.squash == 0.0 && b.scale <= 1.0).map(|b| b.center).collect();
                if s.frame() % 5 == 0 {
                    let mut n = 0; let mut n3 = 0;
                    for i in 0..act.len() { let mut w = f32::MAX; for j in 0..act.len() { if i != j { let d = (act[i][0]-act[j][0]).hypot(act[i][1]-act[j][1]); w = w.min(d); } }
                        n += u32::from(w < r); n3 += u32::from(w < 1.4*r); }
                    over_max = over_max.max(n); over_sum += n; o30 = o30.max(n3);
                }
            }
            let t = std::time::Instant::now();
            s.advance_frame(&mut e);
            if snap.finale.is_none() { running += t.elapsed(); }
        }
        let _ = t0;
        let sq = e.iter().filter(|e| e.event.kind == EventKind::Squeeze).count();
        println!("{motion:?} {length} s{seed:2} {line} | end {} {:.1}s sq {sq} held {held_max} >50% max {over_max} sum {over_sum} >30% {o30} | {:.2} ms/frame", snap.count, s.video_time()-3.0, running.as_secs_f64()*1000.0/(s.frame()-180) as f64);
    }
}
