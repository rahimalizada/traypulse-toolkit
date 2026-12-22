use super::*;
struct Temp(PathBuf);
impl Drop for Temp {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}
fn archive() -> (Temp, Archive) {
  let root = std::env::temp_dir().join(format!(
    "ai-traypulse-history-{}-{}",
    std::process::id(),
    std::thread::current()
      .name()
      .unwrap_or("test")
      .replace(':', "_")
  ));
  fs::create_dir(&root).unwrap();
  let a = Archive::open(Settings {
    root: root.clone(),
    ..Default::default()
  })
  .unwrap();
  (Temp(root), a)
}
fn sample(at: i64, cpu: f32) -> Frame {
  let mut f = Frame::new(at);
  f.core[0] = cpu;
  f.peaks = f.core;
  let mut values = [NA; FIELDS];
  values[0] = cpu;
  values[2] = 10.;
  f.rows.push(Task {
    key: (10, 11),
    name: "Sample.exe".into(),
    values,
    peak: cpu,
    seconds: 1,
  });
  f
}
#[test]
fn spikes_totals_missing_values_and_reused_pid() {
  let (_dir, mut a) = archive();
  let mut stream = Stream::default();
  for i in 0..10 {
    let mut f = sample(7200 + i, if i == 1 { 90. } else { 0. });
    if i >= 5 {
      f.rows[0].key.1 = 12
    }
    stream.push(f, &mut a, false).unwrap()
  }
  let q = Query {
    span: 300,
    range: true,
    ..Default::default()
  };
  let d = explore(&a, &Stream::default(), &q, 7210);
  assert_eq!(d.points.len(), 2);
  assert_eq!(d.points[0].peaks[0], 90.);
  assert_eq!(d.points[0].core[0], 18.);
  assert!(d.points[0].core[1].is_nan());
  assert_eq!(d.rows.len(), 2);
  let r = d.rows.iter().find(|r| r.task.key.1 == 11).unwrap();
  assert_eq!(r.peak, 90.);
  assert_eq!(r.seconds, 5);
  assert_eq!(r.task.values[2], 50.);
  let q = Query {
    from: 7206,
    to: 7206,
    ..q
  };
  assert_eq!(explore(&a, &stream, &q, 7210).rows.len(), 2);
}
#[test]
fn interrupted_corrupt_and_older_frames() {
  let frame = sample(2000, 88.);
  let bytes = storage::packet(&frame).unwrap();
  let mut bad = bytes.clone();
  bad[20] ^= 255;
  let buf = [bad, bytes.clone(), bytes[..18].to_vec()].concat();
  let mut seen = 0;
  assert!(storage::scan(&buf[..], |f| {
    assert_eq!(f.at, 2000);
    seen += 1
  })
  .unwrap());
  assert_eq!(seen, 1);
  let empty = storage::packet(&Frame::new(100)).unwrap();
  let mut legacy = empty[12..].to_vec();
  legacy.drain(10 + 4 * CORE..10 + 8 * CORE);
  let upgraded = storage::decode(&legacy, b'1').unwrap();
  assert_ne!(upgraded.flags & PARTIAL, 0);
  assert!(storage::decode(&legacy[..8], b'1').is_none());
}
#[test]
fn disk_failure_quota_retention_and_delete() {
  let (_dir, mut a) = archive();
  let frame = sample(3600, 1.);
  a.config.quota = 1;
  assert_eq!(
    a.append(&frame, false).unwrap_err().kind(),
    io::ErrorKind::StorageFull
  );
  assert_eq!(a.size, 0);
  a.config.quota = storage::packet(&frame).unwrap().len() as u64 * 2;
  for _ in 0..5 {
    a.append(&frame, false).unwrap();
    assert!(a.size <= a.config.quota)
  }
  a.config.days = 1;
  a.prune(7200 + 86400 - 1, 0, false).unwrap();
  assert!(a.size > 0);
  a.prune(7200 + 86400, 0, false).unwrap();
  assert_eq!(a.size, 0);
  fs::write(a.config.root.join("keep.txt"), "unrelated").unwrap();
  a.append(&frame, true).unwrap();
  a.append(&frame, false).unwrap();
  a.clear(true).unwrap();
  assert_eq!(a.files.len(), 1);
  assert!(!a.files[0].watch);
  a.clear(false).unwrap();
  assert_eq!(a.size, 0);
  assert!(a.config.root.join("keep.txt").exists())
}
#[test]
fn compact_reopen_and_preserve_peaks() {
  let (_dir, mut a) = archive();
  for t in 0..12 {
    a.append(&sample(7200 + t, if t == 4 { 100. } else { 0. }), false)
      .unwrap()
  }
  a.compact(86400 * 10).unwrap();
  let a = Archive::open(a.config.clone()).unwrap();
  let mut points = vec![];
  assert!(!a.read(0, 7500, false, |f| points.push(f)));
  assert_eq!(points.len(), 1);
  assert_eq!(points[0].peaks[0], 100.);
  assert_eq!(points[0].rows[0].peak, 100.)
}
#[test]
fn gap_clock_jump_and_bounded_buffers() {
  let (_dir, mut a) = archive();
  let mut s = Stream::default();
  for i in 0..1300 {
    s.push(sample(10000 + i, 1.), &mut a, false).unwrap()
  }
  assert!(s.recent.len() <= 600 && s.bytes <= 6 * 1024 * 1024);
  s.push(sample(12000, 3.), &mut a, false).unwrap();
  let q = Query {
    span: 3600,
    ..Default::default()
  };
  let d = explore(&a, &s, &q, 12000);
  assert!(d.gaps > 0 && d.points.len() <= 1250);
  s.push(sample(11000, 1.), &mut a, false).unwrap();
  assert_ne!(s.recent[0].flags & CLOCK, 0)
}
#[test]
fn watch_uses_path_and_falls_back_to_exact_instance() {
  let mut w = Watch {
    path: r"C:\A\app.exe".into(),
    name: "app.exe".into(),
    key: (1, 2),
    on: true,
  };
  let mut p = Process {
    pid: 5,
    started: 6,
    image: r"c:\a\APP.exe".into(),
    ..Default::default()
  };
  assert!(w.matches(&p));
  p.image = r"C:\B\app.exe".into();
  assert!(!w.matches(&p));
  w.path.clear();
  assert!(!w.matches(&p));
  p.pid = 1;
  p.started = 2;
  assert!(w.matches(&p));
  p.started = 3;
  assert!(!w.matches(&p))
}

#[test]
fn watch_restart_stop_resume_and_delete() {
  let (_dir, a) = archive();
  let config = a.config.clone();
  let mut e = Engine::from_archive(a, String::new());
  e.action(Action::Watch(Watch {
    name: "Sample.exe".into(),
    path: "C:/Test/Sample.exe".into(),
    key: (10, 11),
    on: true,
  }))
  .unwrap();
  e.streams[1]
    .push(sample(12300, 24.), &mut e.archive, true)
    .unwrap();
  drop(e);
  let mut e = Engine::from_archive(Archive::open(config).unwrap(), String::new());
  assert!(!e.watch.on && e.message.contains("interrupted"));
  assert_eq!(e.watch.path, "C:/Test/Sample.exe");
  e.action(Action::ToggleWatch).unwrap();
  assert!(e.watch.on);
  e.action(Action::ToggleWatch).unwrap();
  assert!(!e.watch.on);
  let q = Query {
    watch: true,
    span: 300,
    ..Default::default()
  };
  assert_eq!(explore(&e.archive, &e.streams[1], &q, 12310).rows.len(), 1);
  e.action(Action::Clear(true)).unwrap();
  assert!(e.archive.files.is_empty() && e.watch.name.is_empty());
}

#[test]
#[ignore = "samples live counters for one temporary five-second frame"]
fn disposable_live_recording() {
  let (_dir, a) = archive();
  let mut e = Engine::from_archive(a, String::new());
  assert!(!e.active());
  e.action(Action::Record).unwrap();
  for _ in 0..5 {
    std::thread::sleep(e.wait());
    e.poll(None);
  }
  e.action(Action::Record).unwrap();
  assert!(!e.active() && e.monitor.is_none() && e.perf.is_none());
  let mut frames = vec![];
  assert!(!e.archive.read(0, now() + 1, false, |f| frames.push(f)));
  assert_eq!(frames.len(), 1);
  let f = frames.last().unwrap();
  assert_eq!(f.seconds, 5);
  println!(
    "frames={} bytes={} extra={} processes={}",
    frames.len(),
    e.archive.size,
    f.extra.len(),
    f.rows.len()
  );
  assert!(f.core[0].is_finite() && f.core[1] > 0. && !f.extra.is_empty() && !f.rows.is_empty());
  assert!(f.rows.len() <= 20);
}
