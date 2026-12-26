use std::{collections::HashSet, thread, time::Duration};
use sysinfo::{Pid, ProcessesToUpdate, System};
fn matches(name: &str, app: &str) -> bool {
    let name = name.trim_end_matches(".exe");
    name == app || (app == "firefox" && name == "firefox-esr")
}
#[cfg(target_os = "linux")]
fn pss(pid: Pid) -> Option<u64> {
    let data = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    data.lines()
        .find_map(|s| s.strip_prefix("Pss:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}
fn main() {
    let mut s = System::new().expect("Falha ao consultar o sistema");
    let mut totals = [(0., 0., 0., 0); 2];
    println!("Mantenha o aplicativo aberto por 10 segundos. CPU de 100% equivale a um núcleo.");
    for tick in 0..=10 {
        s.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .without_tasks()
                .with_cpu()
                .with_memory(),
        );
        if tick == 0 {
            thread::sleep(Duration::from_secs(1));
            continue;
        }
        let ps = s.processes();
        for (app, (rss, cpu, shared, n)) in ["spotify", "firefox"].into_iter().zip(&mut totals) {
            let mut ids: HashSet<Pid> = ps
                .iter()
                .filter(|(_, p)| matches(&p.name().to_string_lossy().to_ascii_lowercase(), app))
                .map(|(&id, _)| id)
                .collect();
            if ids.is_empty() {
                continue;
            }
            loop {
                let old = ids.len();
                for (&id, p) in ps {
                    if p.parent().is_some_and(|parent| ids.contains(&parent)) {
                        ids.insert(id);
                    }
                }
                if ids.len() == old {
                    break;
                }
            }
            *n += 1;
            for id in ids {
                *rss += ps[&id].memory() as f64 / 1048576.;
                *cpu += ps[&id].cpu_usage() as f64;
                #[cfg(target_os = "linux")]
                {
                    *shared += pss(id).map_or(f64::NAN, |kb| kb as f64 / 1024.);
                }
                #[cfg(not(target_os = "linux"))]
                {
                    *shared = f64::NAN;
                }
            }
        }
        if tick < 10 {
            thread::sleep(Duration::from_secs(1));
        }
    }
    for (app, (rss, cpu, shared, n)) in ["Spotify", "Firefox"].into_iter().zip(totals) {
        if n == 0 {
            println!("{app} fechado");
            continue;
        }
        let count = n as f64;
        print!(
            "{app} ({n}/10) RSS {:.1} MiB | CPU {:.2}%",
            rss / count,
            cpu / count
        );
        if shared.is_finite() {
            print!(" | PSS {:.1} MiB", shared / count)
        }
        println!();
    }
}
#[test]
fn nomes() {
    assert!(matches("firefox-esr", "firefox"));
    assert!(matches("spotify.exe", "spotify"));
    assert!(!matches("spotify-helper", "spotify"));
}
