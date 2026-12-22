use sekans_config::*;
use sekans_sim::*;
// FILL=1 ; motion fill length T seed n dump?
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let motion = match a[0].as_str() { "spin" => BladeMotion::Spin, "opposed" => BladeMotion::Opposed, "scissors" => BladeMotion::Scissors, _ => BladeMotion::Press };
    let fill: f32 = a[1].parse().unwrap();
    let n: u32 = a[5].parse().unwrap();
    let r = 400.0 * (fill / n as f32).sqrt();
    let length: f32 = match a[2].as_str() { "d" => limits::default_blade_length(motion, r), "l" => limits::longest_blade(motion, r), x => x.parse().unwrap() };
    let dump = a.get(6).map(|x| x.parse::<u64>().unwrap());
    for seed in a[4].split(',').map(|x| x.parse::<u64>().unwrap()) {
        let mut config = ProjectConfig { seed, ..Default::default() };
        let GameConfig::BallMultiplier(game) = &mut config.mode;
        game.blade_motion = motion; game.blade_length = length; game.squeeze_duration = a[3].parse().unwrap();
        game.ball_radius = r; game.goal = n; game.max_balls = n; game.time_limit = 60.0;
        let mut s = Simulation::from_config(&config).unwrap();
        let mut e = Vec::new();
        let mut snaps: Vec<Snapshot> = Vec::new();
        let t = std::time::Instant::now();
        while s.status() == RunStatus::Running {
            let mut snap = Snapshot::default(); s.snapshot(&mut snap); snaps.push(snap);
            s.advance_frame(&mut e);
        }
        let ms = t.elapsed().as_secs_f64()*1000.0/s.frame() as f64;
        let mut line = String::new();
        for f in (0..snaps.len()).step_by(180) { line += &format!("{:5}", snaps[f].count); }
        let t9 = snaps.iter().position(|s| s.count as f32 >= 0.9*n as f32).map_or(-1.0, |f| f as f32/60.0);
        // last 3 s
        let (mut o10,mut o30,mut o50,mut held,mut k)=(0,0,0,0,0); let mut hm=0;
        let mut speed=0.0;
        for f in (snaps.len().saturating_sub(180)..snaps.len()).step_by(6) {
            let sn=&snaps[f]; k+=1;
            let h=sn.balls.iter().filter(|b| b.scale==0.0).count(); held+=h; hm=hm.max(h);
            let act: Vec<[f32;2]> = sn.balls.iter().filter(|b| b.scale > 0.0 && b.squash == 0.0 && b.scale <= 1.0).map(|b| b.center).collect();
            for i in 0..act.len() { let mut w=f32::MAX; for j in 0..act.len() { if i!=j { w=w.min((act[i][0]-act[j][0]).hypot(act[i][1]-act[j][1])); } }
                let o=1.0-w/(2.0*r); o10+=u32::from(o>0.1); o30+=u32::from(o>0.3); o50+=u32::from(o>0.5); }
            if f>0 { for i in 0..snaps[f-1].balls.len() { let (p,q)=(sn.balls[i].center,snaps[f-1].balls[i].center); speed+=((p[0]-q[0]).hypot(p[1]-q[1])/snaps[f-1].balls.len() as f32) as f64; } }
        }
        let kf=k as f32;
        eprintln!("{motion:?} fill {fill} r {r:.2} L {length} T{} s{seed} {line} | end {} {:.1}s t90 {t9:.1} | last3s/frame o10 {:.0} o30 {:.1} o50 {:.1} held {:.0} max {hm} way {:.1} px | {ms:.2} ms", a[3], e.last().unwrap().event.count, s.video_time(), o10 as f32/kf,o30 as f32/kf,o50 as f32/kf,held as f32/kf, speed/k as f64);
        if let Some(step)=dump { let len=snaps.len() as u64; for i in (0..8).rev() { let f=(len-1).saturating_sub(i*step) as usize; let snap=&snaps[f];
            println!("F {} {} {} {}", snap.ball_radius, snap.hub_radius, snap.count, f as f32/60.0);
            for a in &snap.arms { println!("A {} {} {} {} {}", a.ends[0][0], a.ends[0][1], a.ends[1][0], a.ends[1][1], a.thickness); }
            for b in &snap.balls { println!("B {} {} {} {} {} {}", b.center[0], b.center[1], b.generation, b.scale, b.squash, b.glow); } } }
    }
}
