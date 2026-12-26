//! Other Linux computers in the Performance tab, read over SSH. Nothing is installed there:
//! one hidden ssh.exe for each prints what the system reports, once a second.
use super::*;
use std::{
  io::{BufRead, BufReader, Read},
  os::windows::process::CommandExt,
  process::{Child, Command, Stdio},
  sync::{Arc, Mutex},
  thread::{JoinHandle, Thread},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// Without a reading for this long, a machine counts as away.
const SILENCE: Duration = Duration::from_secs(6);
/// The wait before the next try to connect.
const RETRY: Duration = Duration::from_secs(10);
/// Facts first, then a block of readings each second. `sh` runs it whatever the login shell
/// is, so it holds no single quotes.
const SCRIPT: &str = r#"exec sh -c '
sed -n "s/^model name[^:]*: */model /p" /proc/cpuinfo | head -n 1
(. /etc/os-release; echo "system $NAME $VERSION_ID")
echo "cores $(cat /sys/devices/system/cpu/cpu[0-9]*/topology/thread_siblings_list | sort -u | wc -l)"
for h in /sys/class/hwmon/hwmon*; do
  case $(cat $h/name) in coretemp|k10temp|zenpower|cpu_thermal) t=$h/temp1_input;; esac
done
while grep -hE "^(cpu|MemTotal|MemAvailable|SwapTotal|SwapFree)" /proc/stat /proc/meminfo; do
  read v < /proc/loadavg; echo "load $v"
  read v < /proc/uptime; echo "up $v"
  [ -n "$t" ] && read v < $t && echo "temp $v"
  echo end || exit
  sleep 1
done'"#;

fn folder(variable: &str, rest: &str) -> Option<PathBuf> {
  Some(PathBuf::from(std::env::var_os(variable)?).join(rest))
}
/// One name on each line. Tests never connect to the machines saved on this PC.
fn list_path() -> Option<PathBuf> {
  folder("LOCALAPPDATA", "TrayPulse Toolkit\\machines.txt").filter(|_| !cfg!(test))
}
/// A name that ssh can't take for an option.
fn valid(name: &str) -> bool {
  !name.is_empty()
    && !name.starts_with('-')
    && name
      .chars()
      .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}
/// The machines to show, by their names in the SSH config.
pub fn saved() -> Vec<String> {
  let text = list_path().and_then(|f| std::fs::read_to_string(f).ok());
  let text = text.unwrap_or_default();
  let names = text.lines().filter(|s| valid(s));
  names.map(String::from).collect()
}
pub fn save(names: &[String]) -> bool {
  list_path().is_some_and(|file| {
    file.parent().is_some_and(|dir| {
      std::fs::create_dir_all(dir).is_ok() && std::fs::write(&file, names.join("\n")).is_ok()
    })
  })
}
/// The names in the user's SSH config.
pub fn known() -> Vec<String> {
  let file = folder("USERPROFILE", ".ssh\\config");
  hosts(
    &file
      .and_then(|f| std::fs::read_to_string(f).ok())
      .unwrap_or_default(),
  )
}
/// The first name of each Host line: the others are aliases, and patterns are no names.
fn hosts(config: &str) -> Vec<String> {
  let mut names = vec![];
  for line in config.lines() {
    // "Host a b" or "Host=a b".
    let line = line.trim_start();
    let Some((key, rest)) = line.split_once([' ', '\t', '=']) else {
      continue;
    };
    if !key.eq_ignore_ascii_case("host") {
      continue;
    }
    let mut words = rest.split_whitespace().map(|w| w.trim_matches('"'));
    let name = words.find(|w| valid(w));
    if let Some(name) = name.map(String::from).filter(|n| !names.contains(n)) {
      names.push(name);
    }
  }
  names
}

/// What a machine counted at one moment.
#[derive(Clone, Default, Debug, PartialEq)]
struct Counts {
  /// Busy and total time, of all cores together and then of each.
  cpu: Vec<(u64, u64)>,
  total: f64,
  available: f64,
  swap: f64,
  swap_free: f64,
  load: String,
  up: f64,
  heat: Option<f64>,
}
#[derive(Default)]
struct Told {
  model: String,
  system: String,
  cores: String,
  pending: Counts,
  latest: Option<(Instant, Counts)>,
  /// Why the last connection ended.
  problem: Option<String>,
}
impl Told {
  fn line(&mut self, line: &str, now: Instant) {
    let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let first = || rest.split(' ').next().unwrap_or("").parse::<f64>();
    let bytes = || first().unwrap_or(0.) * 1024.;
    let p = &mut self.pending;
    match key {
      "model" => self.model = short(rest),
      "system" => self.system = rest.into(),
      "cores" => self.cores = rest.into(),
      "MemTotal:" => p.total = bytes(),
      "MemAvailable:" => p.available = bytes(),
      "SwapTotal:" => p.swap = bytes(),
      "SwapFree:" => p.swap_free = bytes(),
      "load" => p.load = rest.split(' ').take(3).collect::<Vec<_>>().join(" / "),
      "up" => p.up = first().unwrap_or(0.),
      "temp" => p.heat = first().ok().map(|v| v / 1000.),
      "end" => {
        self.latest = Some((now, std::mem::take(p)));
        self.problem = None;
      }
      _ if key.starts_with("cpu") => {
        // user nice system idle iowait irq softirq steal. Guest time is part of user time.
        let times = rest.split(' ').take(8).map(|v| v.parse().unwrap_or(0));
        let times = times.collect::<Vec<u64>>();
        let total = times.iter().sum::<u64>();
        let idle = times.iter().skip(3).take(2).sum::<u64>();
        p.cpu.push((total - idle, total));
      }
      _ => {}
    }
  }
}
/// "Core i7-8750H" for "Intel(R) Core(TM) i7-8750H CPU @ 2.20GHz".
fn short(model: &str) -> String {
  let name = model.replace("(R)", "").replace("(TM)", "");
  let name = name.split(" @").next().unwrap_or("").replace(" CPU", "");
  let name = name.trim();
  name.strip_prefix("Intel ").unwrap_or(name).into()
}
/// Share of busy time between two readings. None when the counters started again.
fn busy(old: &Counts, new: &Counts) -> Vec<Option<f64>> {
  let core = |(i, &(work, total)): (usize, &(u64, u64))| {
    let &(before, start) = old.cpu.get(i)?;
    let time = total.checked_sub(start).filter(|&t| t > 0)?;
    Some((100. * work.checked_sub(before)? as f64 / time as f64).min(100.))
  };
  new.cpu.iter().enumerate().map(core).collect()
}

#[derive(Default)]
struct Link {
  told: Told,
  child: Option<Child>,
  closed: bool,
}
/// A machine, and the thread that keeps its connection.
pub struct Machine {
  pub name: String,
  link: Arc<Mutex<Link>>,
  thread: Thread,
  shown: Option<(Instant, Counts)>,
  loads: Vec<Option<f64>>,
}
impl Drop for Machine {
  fn drop(&mut self) {
    let mut link = self.link.lock().unwrap();
    link.closed = true;
    if let Some(child) = &mut link.child {
      let _ = child.kill();
    }
    self.thread.unpark();
  }
}
fn connect(name: &str) -> std::io::Result<Child> {
  let ssh = folder("SystemRoot", "System32\\OpenSSH\\ssh.exe").unwrap_or_default();
  let mut command = Command::new(ssh);
  command.arg("-T");
  for option in [
    // Nobody is there to answer a question.
    "BatchMode=yes",
    "ConnectTimeout=8",
    "ServerAliveInterval=5",
    "ServerAliveCountMax=2",
    "ClearAllForwardings=yes",
    "ForwardAgent=no",
    "ForwardX11=no",
    "PermitLocalCommand=no",
  ] {
    command.args(["-o", option]);
  }
  command
    .args([name, SCRIPT])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .creation_flags(CREATE_NO_WINDOW)
    .spawn()
}
/// Connects again and again until the machine is dropped.
fn keep(name: &str, link: &Mutex<Link>) {
  loop {
    let mut now = link.lock().unwrap();
    if now.closed {
      return;
    }
    let problem = match connect(name) {
      Ok(mut child) => {
        let (output, errors) = (child.stdout.take(), child.stderr.take());
        now.told.pending = Counts::default();
        now.child = Some(child);
        drop(now);
        for line in BufReader::new(output.unwrap())
          .lines()
          .map_while(Result::ok)
        {
          link.lock().unwrap().told.line(&line, Instant::now());
        }
        let mut text = String::new();
        let _ = errors.unwrap().read_to_string(&mut text);
        now = link.lock().unwrap();
        if let Some(mut child) = now.child.take() {
          let _ = child.kill();
          let _ = child.wait();
        }
        let last = text.lines().map(str::trim).rfind(|s| !s.is_empty());
        last.unwrap_or("The connection ended").to_string()
      }
      Err(_) => "Windows' OpenSSH client is missing".into(),
    };
    now.told.problem = Some(problem);
    drop(now);
    std::thread::park_timeout(RETRY);
  }
}
impl Machine {
  fn new(name: String) -> Self {
    let link = Arc::new(Mutex::new(Link::default()));
    let (shared, host) = (link.clone(), name.clone());
    let handle: JoinHandle<()> = std::thread::spawn(move || keep(&host, &shared));
    Self {
      name,
      link,
      thread: handle.thread().clone(),
      shown: None,
      loads: vec![],
    }
  }
  pub fn read(&mut self, now: Instant) -> Reading {
    let link = self.link.lock().unwrap();
    device(
      &self.name,
      &link.told,
      &mut self.shown,
      &mut self.loads,
      now,
    )
  }
}
/// Connects to the machines in the list and leaves those that are no longer in it.
pub fn follow(machines: &mut Vec<Machine>, names: Vec<String>) {
  let mut old = std::mem::take(machines);
  for name in names {
    let at = old.iter().position(|m| m.name == name);
    machines.push(at.map_or_else(|| Machine::new(name), |i| old.swap_remove(i)));
  }
}

/// The entry of one machine. `shown` and `loads` are what it showed last.
fn device(
  name: &str,
  told: &Told,
  shown: &mut Option<(Instant, Counts)>,
  loads: &mut Vec<Option<f64>>,
  now: Instant,
) -> Reading {
  let mut d = Reading::new(&format!("{MACHINE}{name}"), name, CPU);
  if let Some((at, counts)) = &told.latest {
    if shown.as_ref().is_none_or(|(last, _)| last < at) {
      let none = Counts::default();
      *loads = busy(shown.as_ref().map_or(&none, |s| &s.1), counts);
      *shown = Some((*at, counts.clone()));
    }
  }
  let known = shown.as_ref();
  let live = known.filter(|(at, _)| now.saturating_duration_since(*at) < SILENCE);
  d.at = live.map(|s| s.0);
  let c = live.map(|s| &s.1);
  let load = |i: usize| c.and(loads.get(i).copied().flatten());
  d.add("Utilization", load(0), "%");
  d.add("Memory", c.map(|c| c.total - c.available), "bytes");
  let memory = d.charts.last_mut().unwrap();
  memory.color = MEMORY;
  memory.max = known.map(|s| s.1.total);
  d.add("Temperature", c.and_then(|c| c.heat), "°C");
  // As many as before while it is away, so the curves stay.
  for i in 1..known.map_or(0, |s| s.1.cpu.len()) {
    d.add(&format!("CPU {}", i - 1), load(i), "%");
  }
  if c.is_some() {
    d.details.push(told.model.clone());
  } else if told.latest.is_none() && told.problem.is_none() {
    d.details.push("Connecting…".into());
  } else {
    d.details.push("Not answering".into());
    d.details.extend(told.problem.clone());
  }
  let text = |f: &dyn Fn(&Counts) -> String| c.map_or("—".into(), f);
  let size = |n: f64| metric(1, Some(n));
  let fixed = |s: &str| if s.is_empty() { "—" } else { s }.to_string();
  let threads = known.map_or(0, |s| s.1.cpu.len().saturating_sub(1));
  d.groups = [
    (
      "Activity",
      vec![
        fact("Load", text(&|c| c.load.clone())),
        fact("Temperature", d.charts[2].format(d.charts[2].value)),
        fact(
          "Up time",
          text(&|c| {
            let hours = c.up as u64 / 3600;
            format!("{}d {}h", hours / 24, hours % 24)
          }),
        ),
      ],
    ),
    (
      "Memory",
      vec![
        fact("In use", text(&|c| size(c.total - c.available))),
        fact("Available", text(&|c| size(c.available))),
        fact(
          "Swap",
          text(&|c| format!("{} / {}", size(c.swap - c.swap_free), size(c.swap))),
        ),
      ],
    ),
    (
      "Processor",
      vec![
        fact("Cores", fixed(&told.cores)),
        fact(
          "Logical processors",
          fixed(&if threads > 0 {
            threads.to_string()
          } else {
            String::new()
          }),
        ),
        fact("System", fixed(&told.system)),
      ],
    ),
  ]
  .map(|(name, rows)| Group { name, rows })
  .into();
  d
}

#[cfg(test)]
mod tests {
  use super::*;
  fn tell(told: &mut Told, at: Instant, busy: u64, idle: u64) {
    let text = format!(
      "cpu  {busy} 0 0 {idle} 0 0 0 0 0 0\ncpu0 {busy} 0 0 {idle} 0 0 0 0 0 0\n\
       MemTotal:       8388608 kB\nMemAvailable:    6291456 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n\
       load 0.27 3.82 4.20 1/300 77\nup 162946.40 99.1\ntemp 72000\nend"
    );
    text.lines().for_each(|l| told.line(l, at));
  }
  #[test]
  fn a_machine_shows_its_load_between_two_readings_and_then_goes_away() {
    let mut told = Told::default();
    let (mut shown, mut loads) = (None, vec![]);
    let start = Instant::now();
    let mut read = |told: &Told, now| device("box", told, &mut shown, &mut loads, now);
    let d = read(&told, start);
    assert_eq!(
      (d.id.as_str(), d.details[0].as_str()),
      ("machine:box", "Connecting…")
    );
    told.line("model Intel(R) Core(TM) i7-8750H CPU @ 2.20GHz", start);
    tell(&mut told, start, 100, 900);
    let d = read(&told, start);
    assert_eq!((d.charts[0].value, d.charts.len()), (None, 4));
    assert_eq!(d.details, ["Core i7-8750H"]);
    let next = start + Duration::from_secs(1);
    tell(&mut told, next, 175, 925);
    for _ in 0..2 {
      // Asked again before the next reading, it says the same.
      let d = read(&told, next);
      assert_eq!(
        (d.charts[0].value, d.charts[3].value),
        (Some(75.), Some(75.))
      );
      assert_eq!(d.charts[1].value, Some(2f64.powi(31)));
      assert_eq!((d.charts[1].max, d.at), (Some(2f64.powi(33)), Some(next)));
      assert_eq!(d.charts[2].value, Some(72.));
      assert_eq!(d.groups[0].rows[0].value, "0.27 / 3.82 / 4.20");
      assert_eq!(d.groups[0].rows[2].value, "1d 21h");
    }
    told.problem = Some("Connection timed out".into());
    let d = read(&told, next + SILENCE);
    assert_eq!(d.details, ["Not answering", "Connection timed out"]);
    assert!(d.charts.iter().all(|c| c.value.is_none()));
    assert_eq!((d.charts.len(), d.at), (4, None));
    // It was restarted: its counters begin again.
    let later = next + Duration::from_secs(60);
    tell(&mut told, later, 5, 10);
    assert_eq!(read(&told, later).charts[0].value, None);
  }
  #[test]
  fn names_come_from_the_ssh_config() {
    let config = "# mine\nHost DellG15 dellg15\n  HostName a.example\nHost *\n  User x\n\
      host=\"box\"\nHost -oProxyCommand=x\nHost DellG15\nMatch host y\n";
    assert_eq!(hosts(config), ["DellG15", "box"]);
  }
  #[test]
  #[ignore = "connects to the machine named in MACHINE"]
  fn reads_a_real_machine() {
    let mut list = vec![];
    follow(&mut list, vec![std::env::var("MACHINE").unwrap()]);
    for _ in 0..12 {
      std::thread::sleep(Duration::from_millis(700));
      let d = list[0].read(Instant::now());
      println!("{:?} {:?} {}", d.at.is_some(), d.details, d.summary());
      for g in &d.groups {
        let rows = g.rows.iter().map(|f| format!("{}={}", f.name, f.value));
        println!("  {}: {}", g.name, rows.collect::<Vec<_>>().join(", "));
      }
    }
    assert!(list[0].read(Instant::now()).charts[0].value.is_some());
    follow(&mut list, vec![]);
  }
}
