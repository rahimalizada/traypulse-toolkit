use super::*;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::time::Instant;
fn row(pid: u32, port: u16, state: u32) -> RowData {
  let e = Endpoint {
    local: ([127, 0, 0, 1], port).into(),
    remote: (state == 5).then(|| ([127, 0, 0, 1], 443).into()),
    pid,
    created: 7,
    state,
  };
  RowData::new(e, 5, 1, App::placeholder("Example.exe"))
}
fn snapshot(rows: Vec<RowData>) -> Snapshot {
  Snapshot {
    rows,
    notice: String::new(),
    status: String::new(),
  }
}
#[test]
fn exact_query_combines_filters_and_expands_matching_apps() {
  let l = Layout::new(1100, 700, false);
  let mut p = Page {
    grouped: true,
    sort: 4,
    ..Default::default()
  };
  p.refresh(
    snapshot(vec![row(55, 8080, 5), row(56, 80, 2), row(55, 8080, 0)]),
    l,
  );
  assert_eq!(p.visible.len(), 1);
  p.choose(0, l);
  assert!(!p.enabled(4) && !p.enabled(14));
  p.query = "80".into();
  p.rebuild(l);
  assert_eq!(p.visible.len(), 1);
  assert_eq!(p.rows[p.visible[0].index].e.local.port(), 80);
  p.query = "443 | 55".into();
  p.rebuild(l);
  assert_eq!(p.visible.len(), 3);
  p.choose(0, l);
  assert!(p.enabled(4) && p.enabled(14) && !p.enabled(6));
  p.protocol = 3;
  p.state = 2;
  p.rebuild(l);
  assert!(p.visible.is_empty());
  p.protocol = 1;
  p.rebuild(l);
  assert_eq!(p.visible.len(), 1);
  assert_eq!(p.counts, [0, 1, 0]);
}
#[test]
fn reused_port_or_pid_does_not_inherit_selection_notes_or_pins() {
  let l = Layout::new(1100, 700, false);
  let mut p = Page::default();
  for change in 0..3 {
    p.refresh(snapshot(vec![row(50, 1234, 5)]), l);
    p.choose(0, l);
    let id = p.selection().unwrap().id();
    p.notes.insert(id, "private".into());
    p.pins.insert(id);
    let mut next = row(50, 1234, 5);
    match change {
      0 => next.e.created += 1,
      1 => next.started += 1,
      _ => next.e.pid += 1,
    }
    p.refresh(snapshot(vec![next]), l);
    assert!(p.notes.is_empty() && p.pins.is_empty() && p.selection().is_none());
  }
}
#[test]
fn unsupported_and_exited_owners_stay_safe() {
  let l = Layout::new(1100, 700, false);
  let mut exited = row(76, 1, 5);
  exited.started = 0;
  let mut system = row(66, 2, 5);
  system.session = 0;
  let mut ipv6 = row(55, 3, 5);
  ipv6.e.local = "[::1]:3".parse().unwrap();
  let mut p = Page::default();
  p.refresh(
    snapshot(vec![exited, system, ipv6, row(0, 4, 0), row(51, 5, 2)]),
    l,
  );
  for i in 0..5 {
    p.choose(i, l);
    assert!(!p.enabled(6));
  }
  p.hide = true;
  p.rebuild(l);
  assert_eq!(p.visible.len(), 3);
  p.query = "76".into();
  p.rebuild(l);
  p.choose(0, l);
  assert!(!p.enabled(14) && !p.enabled(4));
}
#[test]
#[ignore = "uses local Windows endpoint tables and a disposable loopback connection"]
fn disposable_loopback() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let server = listener.local_addr().unwrap();
  let stream = TcpStream::connect(server).unwrap();
  let (_peer, _) = listener.accept().unwrap();
  let local = stream.local_addr().unwrap();
  let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
  let udp6 = UdpSocket::bind("[::1]:0").ok();
  let tcp6 = TcpListener::bind("[::1]:0").ok();
  let mut reader = Reader::default();
  let pid = std::process::id();
  for _ in 0..2 {
    let start = Instant::now();
    let snap = reader.collect(None);
    println!(
      "endpoints={} elapsed={:?} partial={}",
      snap.rows.len(),
      start.elapsed(),
      !snap.notice.is_empty()
    );
    let found = |addr, protocol| {
      snap
        .rows
        .iter()
        .any(|r| r.e.pid == pid && r.e.local == addr && r.e.protocol() == protocol && r.started > 0)
    };
    assert!(found(server, 1));
    assert!(found(udp.local_addr().unwrap(), 3));
    if let Some(v) = &udp6 {
      assert!(found(v.local_addr().unwrap(), 4))
    }
    if let Some(v) = &tcp6 {
      assert!(found(v.local_addr().unwrap(), 2))
    }
  }
  let snap = reader.collect(None);
  let r = snap
    .rows
    .iter()
    .find(|r| r.e.local == local && r.e.remote == Some(server) && r.e.pid == pid)
    .unwrap();
  assert!(r.e.supported());
  let mut stale = r.e;
  stale.created -= 1;
  assert!(reader
    .close((stale, r.started))
    .unwrap_err()
    .starts_with("Connection changed"));
  assert!(reader.close((r.e, r.started - 1)).is_err());
  match reader.close(r.id()) {
    Ok(_) => assert!(!reader.collect(None).rows.iter().any(|s| s.id() == r.id())),
    Err(e) => {
      assert!(e.starts_with("Access denied"), "{e}");
      println!("Standard-user close denied by Windows");
    }
  }
}
