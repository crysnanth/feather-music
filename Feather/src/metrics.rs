use crate::Result;
use std::{collections::HashMap, fs, time::Instant};

#[derive(Default)]
struct Sample {
    memory: f64,
    ticks: HashMap<(u32, u64), u64>,
}
fn counters(pid: u32) -> Option<(u64, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<_> = stat.rsplit_once(") ")?.1.split_whitespace().collect();
    let number = |n: usize| fields.get(n)?.parse::<u64>().ok();
    Some((number(19)?, number(11)? + number(12)?))
}
impl Sample {
    fn add(&mut self, pid: u32) -> Option<()> {
        let (start, ticks) = counters(pid)?;
        self.memory += pss(&pid.to_string())?;
        self.ticks.insert((pid, start), ticks);
        Some(())
    }
    fn summary(&self, previous: &Self, elapsed_ticks: f64) -> String {
        let mut total = 0;
        let mut common = 0;
        for (id, ticks) in &self.ticks {
            if let Some(old) = previous.ticks.get(id) {
                total += ticks.saturating_sub(*old);
                common += 1;
            }
        }
        let cpu = if common == 0 {
            "—".into()
        } else {
            format!("{:.2}%", total as f64 * 100. / elapsed_ticks)
        };
        let note = if common != self.ticks.len() || common != previous.ticks.len() {
            " (parcial)"
        } else {
            ""
        };
        format!("{:.1} MiB · CPU {cpu}{note}", self.memory)
    }
}
fn snapshot(pid: u32) -> Result<[Sample; 2]> {
    let mut app = Sample::default();
    if fs::read_to_string(format!("/proc/{pid}/comm"))?.trim() != "feather" {
        return Err("Informe o PID de um processo feather ativo.".into());
    }
    app.add(pid).ok_or("Feather indisponível")?;
    let mut browser = Sample::default();
    for item in fs::read_dir("/proc")?.flatten() {
        let Ok(n) = item.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if fs::read_to_string(item.path().join("comm")).is_ok_and(|s| s.trim() == "brave") {
            if browser.add(n).is_none() {
                browser.memory = f64::NAN;
            }
        }
    }
    Ok([app, browser])
}
pub struct Monitor {
    pid: u32,
    hz: f64,
    before: [Sample; 2],
    last: Instant,
    baseline: f64,
}
impl Monitor {
    pub fn new(pid: u32) -> Result<Self> {
        let hz = String::from_utf8(
            std::process::Command::new("/usr/bin/getconf")
                .arg("CLK_TCK")
                .output()?
                .stdout,
        )?
        .trim()
        .parse::<u32>()?;
        if hz == 0 {
            return Err("Frequência de relógio inválida".into());
        }
        let before = snapshot(pid)?;
        Ok(Self {
            pid,
            hz: hz.into(),
            baseline: before[1].memory,
            before,
            last: Instant::now(),
        })
    }
    pub fn report(&mut self) -> Result<String> {
        let now = snapshot(self.pid)?;
        let secs = self.last.elapsed().as_secs_f64();
        let ticks = secs * self.hz;
        let mut line = format!("Feather {}\n", now[0].summary(&self.before[0], ticks));
        if !now[1].ticks.is_empty() && now[1].memory.is_finite() {
            line += &format!(
                "Brave (todas as abas) {}",
                now[1].summary(&self.before[1], ticks)
            );
            if self.baseline > 0. && self.baseline.is_finite() {
                line += &format!(
                    " · {:+.1} MiB desde o início",
                    now[1].memory - self.baseline
                )
            }
        } else {
            line += "Brave indisponível nesta amostra"
        }
        line += &format!("\nRAM PSS atual · CPU dos últimos {secs:.0} s (100% = 1 núcleo)");
        self.before = now;
        self.last = Instant::now();
        Ok(line)
    }
}
#[test]
fn cpu() {
    let mut s = Sample::default();
    s.ticks.insert((10, 34), 100);
    let mut t = Sample::default();
    t.ticks.insert((10, 34), 150);
    assert!(t.summary(&s, 200.).contains("25.00%"));
    t.ticks.insert((11, 55), 100);
    assert!(t.summary(&s, 200.).contains("parcial"));
    assert!(counters(std::process::id()).is_some());
}

fn pss(pid: &str) -> Option<f64> {
    let content = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    let kb = content
        .lines()
        .find_map(|line| line.strip_prefix("Pss:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    Some(kb as f64 / 1024.)
}

#[test]
fn memoria() {
    assert!(pss("self").unwrap() > 0.);
}
