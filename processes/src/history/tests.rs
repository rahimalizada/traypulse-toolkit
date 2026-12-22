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
    ticks: 1,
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
  assert_eq!(d.points.len(), 10);
  assert_eq!(d.points[1].peaks[0], 90.);
  assert_eq!(d.points[2].core[0], 0.);
  assert!(d.points[0].core[1].is_nan());
  assert_eq!(d.rows.len(), 2);
  let r = d.rows.iter().find(|r| r.task.key.1 == 11).unwrap();
  assert_eq!(r.peak, 90.);
  assert_eq!(r.number(17), 2.5);
  assert_eq!(r.task.values[2], 25.);
  let q = Query {
    from: 7206,
    to: 7206,
    ..q
  };
  assert_eq!(explore(&a, &stream, &q, 7210).rows.len(), 2);
}
/// One frame as earlier releases wrote it: a single frame, timed in seconds.
fn old_packet(version: u8, at: i64) -> Vec<u8> {
  let text = |b: &mut Vec<u8>, s: &str| {
    b.extend((s.len() as u16).to_le_bytes());
    b.extend(s.as_bytes())
  };
  let mut b = at.to_le_bytes().to_vec();
  b.extend([5, 0]);
  let numbers = if version >= b'2' { 2 * CORE } else { CORE };
  b.extend([20f32.to_le_bytes()].concat().repeat(numbers));
  b.extend(1u16.to_le_bytes());
  text(&mut b, "Disk 0 · Active [%]");
  b.extend(7f32.to_le_bytes());
  b.extend(1u16.to_le_bytes());
  text(&mut b, "Sample.exe");
  b.extend(10u32.to_le_bytes());
  b.extend(11i64.to_le_bytes());
  if version >= b'3' {
    b.extend(80f32.to_le_bytes());
    b.push(4)
  }
  b.extend(3f32.to_le_bytes().repeat(FIELDS));
  let mut out = vec![b'T', b'P', b'H', version];
  out.extend((b.len() as u32).to_le_bytes());
  out.extend(storage::checksum(&b).to_le_bytes());
  out.extend(b);
  out
}
#[test]
fn recordings_from_earlier_releases_stay_readable() {
  let (_dir, a) = archive();
  // Earlier releases named the file after its hour in seconds, as this one does.
  let hour = 1_700_000_000 / 3600 * 3600;
  let bytes = [b'1', b'2', b'3'].map(|v| old_packet(v, hour + 10 * (v - b'0') as i64));
  let path = a.config.root.join(format!("system-{hour}-5.tph"));
  fs::write(path, bytes.concat()).unwrap();
  let mut a = Archive::open(a.config.clone()).unwrap();
  let new = (hour + 40) * TICK + 1;
  a.append(&[sample(new, 1.)], false).unwrap();
  let mut frames = vec![];
  assert!(!a.read(hour * TICK, new, false, false, |f| frames.push(f)));
  assert_eq!(
    frames.iter().map(|f| f.at).collect::<Vec<_>>(),
    [
      (hour + 10) * TICK,
      (hour + 20) * TICK,
      (hour + 30) * TICK,
      new
    ]
  );
  for f in &frames[..3] {
    assert_eq!(f.ticks as i64, 5 * TICK);
    assert_eq!((f.core[0], f.get("Disk 0 · Active [%]")), (20., 7.));
    assert_eq!((&*f.rows[0].name, f.rows[0].key), ("Sample.exe", (10, 11)));
  }
  assert_ne!(frames[0].flags & PARTIAL, 0);
  let row = &frames[2].rows[0];
  assert_eq!((row.peak, row.ticks as i64), (80., 4 * TICK));
  // An old file still shrinks to minute frames.
  a.compact(new + 10 * DAY).unwrap();
  let q = Query {
    span: 5 * MINUTE,
    range: true,
    ..Default::default()
  };
  let d = explore(&a, &Stream::default(), &q, new);
  assert!(!d.bad && d.rows[0].peak == 80.);
}
#[test]
fn half_seconds_blocks_and_hour_ends() {
  let (_dir, mut a) = archive();
  let mut s = Stream::default();
  for i in 0..14 {
    s.push(sample(HOUR - 4 + i, i as f32), &mut a, false)
      .unwrap()
  }
  // Four readings before the hour, then a full block after it.
  assert_eq!(
    a.files.iter().map(|f| f.hour).collect::<Vec<_>>(),
    [0, HOUR]
  );
  let mut seen = vec![];
  assert!(!a.read(0, 2 * HOUR, false, false, |f| seen.push((f.at, f.core[0]))));
  let expected: Vec<_> = (0..14).map(|i| (HOUR - 4 + i, i as f32)).collect();
  assert_eq!(seen, expected);
  let (whole, half) = (stamp(DAY, true), stamp(DAY + 1, true));
  assert!(!whole.contains('.') && half.contains(".5"));
}
#[test]
fn interrupted_and_corrupt_blocks() {
  let bytes = storage::packet(&[sample(2000, 88.), sample(2001, 90.)], 20).unwrap();
  let mut bad = bytes.clone();
  bad[20] ^= 255;
  let buf = [bad, bytes.clone(), bytes[..18].to_vec()].concat();
  let read = |coarse| {
    let mut seen = vec![];
    let bad = storage::scan(io::Cursor::new(&buf), coarse, |f| {
      seen.push((f.at, f.peaks[0], f.ticks))
    });
    (bad.unwrap(), seen)
  };
  assert_eq!(read(false), (true, vec![(2000, 88., 1), (2001, 90., 1)]));
  assert_eq!(read(true), (true, vec![(2001, 90., 2)]));
  assert!(storage::decode(&bytes[12..40], b'4', &mut vec![]).is_none());
}
#[test]
#[ignore = "writes and times a full day of readings"]
fn a_day_of_readings_stays_quick() {
  let (_dir, mut a) = archive();
  let end = 2 * DAY;
  let names: Vec<Arc<str>> = (0..60)
    .map(|i| format!("Network adapter number {i} · Receive [B/s]").into())
    .collect();
  let rows: Vec<Task> = (0..20)
    .map(|i| Task {
      key: (i, 1),
      name: format!("program-{i}.exe").into(),
      ..sample(0, i as f32).rows[0].clone()
    })
    .collect();
  let mut block = vec![];
  for at in DAY..end {
    let mut f = sample(at, 5.);
    f.extra = names.iter().map(|n| (n.clone(), 1.)).collect();
    f.rows = rows.clone();
    block.push(f);
    if block.len() == BLOCK {
      a.append(&block, false).unwrap();
      block.clear()
    }
  }
  println!("one day: {} MiB", a.size / MIB);
  for (span, name) in &SPANS[..6] {
    let q = Query {
      span: *span,
      ..Default::default()
    };
    let start = Instant::now();
    let d = explore(&a, &Stream::default(), &q, end);
    println!("{name}: {} points, {:?}", d.points.len(), start.elapsed());
  }
}
#[test]
fn disk_failure_quota_retention_and_delete() {
  let (_dir, mut a) = archive();
  let frame = sample(HOUR, 1.);
  a.config.quota = 1;
  assert_eq!(
    a.append(&[frame.clone()], false).unwrap_err().kind(),
    io::ErrorKind::StorageFull
  );
  assert_eq!(a.size, 0);
  a.config.quota = storage::packet(&[frame.clone()], 20).unwrap().len() as u64 * 2;
  for _ in 0..5 {
    a.append(&[frame.clone()], false).unwrap();
    assert!(a.size <= a.config.quota)
  }
  a.config.days = 1;
  a.prune(2 * HOUR + DAY - 1, 0, false).unwrap();
  assert!(a.size > 0);
  a.prune(2 * HOUR + DAY, 0, false).unwrap();
  assert_eq!(a.size, 0);
  fs::write(a.config.root.join("keep.txt"), "unrelated").unwrap();
  a.append(&[frame.clone()], true).unwrap();
  a.append(&[frame.clone()], false).unwrap();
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
    a.append(&[sample(7200 + t, if t == 4 { 100. } else { 0. })], false)
      .unwrap()
  }
  a.compact(10 * DAY).unwrap();
  let a = Archive::open(a.config.clone()).unwrap();
  let mut points = vec![];
  assert!(!a.read(0, 7500, false, false, |f| points.push(f)));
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
  assert!(s.recent.len() <= 1200 && s.bytes <= 6 * 1024 * 1024);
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
fn gaps_say_why() {
  let (_dir, mut a) = archive();
  let why = |last| reason(cause(last, 100, 200)).unwrap();
  assert_eq!(
    [50, 150, 250].map(why),
    ["PC was off", "TrayPulse was closed", "Recording was off"]
  );
  assert_eq!(a.latest(false), None);
  let mut s = Stream::default();
  let mut add = |s: &mut Stream, at| {
    let mut f = sample(at, 1.);
    s.explain(&mut f, &a, false);
    s.push(f, &mut a, false).unwrap();
  };
  let t = now() - MINUTE;
  add(&mut s, t);
  add(&mut s, t + 1);
  s.slept -= 60 * TICK;
  add(&mut s, t + 20);
  s.off = true;
  add(&mut s, t + 40);
  add(&mut s, t + 60);
  let flags: Vec<_> = s.recent.iter().map(|f| reason(f.flags)).collect();
  let (off, asleep) = (Some("Recording was off"), Some("PC was asleep"));
  assert_eq!(flags, [None, None, asleep, off, None]);
  s.flush(&mut a, false).unwrap();
  assert!(a.latest(false).is_some_and(|at| at >= t && at <= t + 60));
  let q = Query {
    span: 300,
    ..Default::default()
  };
  let d = explore(&a, &Stream::default(), &q, t + 61);
  let texts: Vec<_> = d.events.iter().map(|e| e.1.as_str()).collect();
  assert!(texts.contains(&"Gap · PC was asleep") && texts.contains(&"Recording gap"));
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
#[ignore = "samples live counters for one temporary block of readings"]
fn disposable_live_recording() {
  let (_dir, a) = archive();
  let mut e = Engine::from_archive(a, String::new());
  assert!(!e.active());
  e.action(Action::Record).unwrap();
  for _ in 0..BLOCK {
    std::thread::sleep(e.wait());
    e.poll(None);
  }
  e.action(Action::Record).unwrap();
  assert!(!e.active() && e.monitor.is_none() && e.perf.is_none());
  let mut frames = vec![];
  assert!(!e
    .archive
    .read(0, now() + 1, false, false, |f| frames.push(f)));
  assert_eq!(frames.len(), BLOCK);
  assert!(frames.last().unwrap().at - frames[0].at <= 6 * TICK);
  let f = frames.last().unwrap();
  assert_eq!(f.ticks, 1);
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
