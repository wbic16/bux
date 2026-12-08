//! bux-box: the node-resident box server for the Ultima
//! spatial lab (ULTIMA-SPATIAL.md).
//!
//! One process runs one Bux box on its ranch node: the
//! machines execute natively here, never in a browser.
//! The server owns the station's physical graph — power
//! cable, video cable, box switch, monitor switch — so
//! every viewer of the Room sees the same plugged /
//! unplugged truth. It serves framebuffers and accepts
//! input over the tailnet (WebSocket preferred, HTTP
//! fallback), and it streams machine state, delta
//! encoded, into the user phext hosted by SQ on this
//! same node (ultima-<node>.phext). On start it restores
//! each machine from that phext: the twin's memory lives
//! on the machine it twins.
//!
//! The emulator core is single-threaded (its Cpu trait
//! is not Send), so the box lives on one dedicated
//! thread; HTTP/WebSocket workers ask it questions over
//! a channel. Std-only: no new dependencies. The
//! hand-rolled HTTP, WebSocket (RFC 6455, server side),
//! SHA-1 and base64 are small and auditable.
//!
//! Usage:
//!   boxserver --for <node> [--host <node>] [--port N]
//!             [--dir <state dir>] [--sq <base url>]
//!             [--disk <launch-disk.img>] [--rate F]
//!             [--variant <label>]
//!
//! Copyright (c) 2026 Phext, Inc. MIT license.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use bux::{Bux, CPU_HZ, MACHINES};

// ---------------------------------------------------------------------------
// base64 (standard alphabet, with padding)

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(s.len());
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 { break; }
        let n = ((chunk[0] as u32) << 18)
            | ((chunk[1] as u32) << 12)
            | ((*chunk.get(2).unwrap_or(&0) as u32) << 6)
            | *chunk.get(3).unwrap_or(&0) as u32;
        out.push((n >> 16) as u8);
        if chunk.len() > 2 { out.push((n >> 8) as u8); }
        if chunk.len() > 3 { out.push(n as u8); }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// SHA-1 (for the WebSocket accept key only)

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bitlen = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for i in 0..5 {
        out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// config

#[derive(Clone)]
struct Config {
    for_node: String,
    host_node: String,
    port: u16,
    dir: String,
    sq: String,
    disk: Option<String>,
    rate: f64,
    variant: String,
}

fn parse_args() -> Config {
    let mut cfg = Config {
        for_node: "aletheia-core".into(),
        host_node: String::new(),
        port: 19770,
        dir: ".".into(),
        sq: "http://127.0.0.1:18999".into(),
        disk: None,
        rate: 1.0,
        variant: format!("{}x{}", MACHINES, CPU_HZ),
    };
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let val = args.get(i + 1).cloned().unwrap_or_default();
        match a {
            "--for" => { cfg.for_node = val; i += 2; }
            "--host" => { cfg.host_node = val; i += 2; }
            "--port" => { cfg.port = val.parse().unwrap_or(19770); i += 2; }
            "--dir" => { cfg.dir = val; i += 2; }
            "--sq" => { cfg.sq = val; i += 2; }
            "--disk" => { cfg.disk = Some(val); i += 2; }
            "--rate" => { cfg.rate = val.parse().unwrap_or(1.0); i += 2; }
            "--variant" => { cfg.variant = val; i += 2; }
            _ => { i += 1; }
        }
    }
    if cfg.host_node.is_empty() {
        cfg.host_node = cfg.for_node.clone();
    }
    cfg
}

// ---------------------------------------------------------------------------
// the physical graph

#[derive(Clone, Copy, Default)]
struct Physical {
    power_cable: bool,
    video_cable: bool,
    box_switch: bool,
    monitor_switch: bool,
}

impl Physical {
    fn powered(&self) -> bool { self.power_cable && self.box_switch }
    fn screen_lit(&self) -> bool {
        self.powered() && self.video_cable && self.monitor_switch
    }
    fn get(&self, field: &str) -> Option<bool> {
        match field {
            "power_cable" => Some(self.power_cable),
            "video_cable" => Some(self.video_cable),
            "box_switch" => Some(self.box_switch),
            "monitor_switch" => Some(self.monitor_switch),
            _ => None,
        }
    }
    fn set(&mut self, field: &str, v: bool) -> bool {
        match field {
            "power_cable" => self.power_cable = v,
            "video_cable" => self.video_cable = v,
            "box_switch" => self.box_switch = v,
            "monitor_switch" => self.monitor_switch = v,
            _ => return false,
        }
        true
    }
}

// ---------------------------------------------------------------------------
// SQ client (tiny HTTP over TcpStream)

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn dechunk(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        let nl = match rest.find("\r\n") { Some(i) => i, None => break };
        let size = usize::from_str_radix(rest[..nl].trim(), 16).unwrap_or(0);
        if size == 0 { break; }
        let start = nl + 2;
        if start + size > rest.len() { break; }
        out.push_str(&rest[start..start + size]);
        rest = &rest[(start + size + 2).min(rest.len())..];
    }
    out
}

fn http_request(addr: &str, request: &str) -> Option<String> {
    let mut stream = TcpStream::connect(addr).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = find(&raw, b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..pos]).to_string();
                    if let Some(cl) = head.lines().find_map(|l| {
                        let l = l.to_ascii_lowercase();
                        l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    }) {
                        if raw.len() >= pos + 4 + cl { break; }
                    }
                }
            }
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let pos = find(text.as_bytes(), b"\r\n\r\n")?;
    let head = &text[..pos];
    if !head.contains(" 200") { return None; }
    let mut body = text[pos + 4..].to_string();
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    Some(body)
}

fn phext_name(cfg: &Config) -> String { format!("ultima-{}", cfg.for_node) }
fn coord() -> &'static str { "1.1.1/1.1.1/1.1.1" }
fn sq_addr(sq_base: &str) -> String {
    sq_base.trim_start_matches("http://").trim_end_matches('/').to_string()
}

fn sq_select(cfg: &Config) -> Option<String> {
    let addr = sq_addr(&cfg.sq);
    let req = format!(
        "GET /api/v2/select?c={}&p={} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        coord(), phext_name(cfg), addr
    );
    http_request(&addr, &req)
}

fn sq_post(cfg: &Config, op: &str, body: &str) -> bool {
    let addr = sq_addr(&cfg.sq);
    let req = format!(
        "POST /api/v2/{}?c={}&p={} HTTP/1.1\r\nHost: {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        op, coord(), phext_name(cfg), addr, body.len(), body
    );
    http_request(&addr, &req).is_some()
}

// ---------------------------------------------------------------------------
// stream records: snapshots + dirty-page deltas

fn snapshot_record(bux: &Bux, idx: usize) -> String {
    let m = &bux.machines[idx];
    let cpu = m.cpu_snapshot();
    let mut payload = Vec::with_capacity(4 + cpu.len() + m.ram().len());
    payload.extend_from_slice(&(cpu.len() as u32).to_le_bytes());
    payload.extend_from_slice(&cpu);
    payload.extend_from_slice(m.ram());
    format!("S {} {} {}", idx, m.cycles(), b64_encode(&payload))
}

fn delta_record(bux: &mut Bux, idx: usize) -> Option<String> {
    let dirty = bux.machines[idx].take_dirty_pages();
    let mut parts: Vec<String> = Vec::new();
    for word in 0..8 {
        let mut bits = dirty[word];
        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let page = word * 64 + bit;
            let start = page * 256;
            if start + 256 <= bux.machines[idx].ram().len() {
                parts.push(format!("{}:{}", page, b64_encode(&bux.machines[idx].ram()[start..start + 256])));
            }
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("D {} {} {}", idx, bux.machines[idx].cycles(), parts.join(" ")))
}

/// Restore every machine from the phext stream (SQ first,
/// then any fallback lines written while SQ was down).
fn restore(cfg: &Config, bux: &mut Bux) -> bool {
    let mut text = String::new();
    if let Some(t) = sq_select(cfg) {
        text.push_str(&t);
    }
    let fb_path = format!("{}/stream-fallback.log", cfg.dir);
    if let Ok(t) = std::fs::read_to_string(&fb_path) {
        text.push_str(&t);
    }
    if text.trim().is_empty() {
        return false;
    }
    struct Acc {
        ram: Vec<u8>,
        cpu: Vec<u8>,
        cycles: u64,
        has_snap: bool,
    }
    let mut accs: Vec<Acc> = (0..MACHINES)
        .map(|_| Acc { ram: vec![0; 64 * 1024], cpu: Vec::new(), cycles: 0, has_snap: false })
        .collect();
    for line in text.lines() {
        let mut it = line.splitn(4, ' ');
        let kind = it.next().unwrap_or("");
        let idx: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
        if idx >= MACHINES {
            continue;
        }
        let cycles: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let rest = it.next().unwrap_or("");
        match kind {
            "S" => {
                if let Some(payload) = b64_decode(rest) {
                    if payload.len() > 4 {
                        let cpu_len = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
                        if payload.len() >= 4 + cpu_len {
                            let acc = &mut accs[idx];
                            acc.cpu = payload[4..4 + cpu_len].to_vec();
                            let ram = &payload[4 + cpu_len..];
                            let n = ram.len().min(acc.ram.len());
                            acc.ram[..n].copy_from_slice(&ram[..n]);
                            acc.cycles = cycles;
                            acc.has_snap = true;
                        }
                    }
                }
            }
            "D" => {
                let acc = &mut accs[idx];
                if !acc.has_snap {
                    continue;
                }
                for part in rest.split(' ') {
                    if let Some((p, b)) = part.split_once(':') {
                        if let (Ok(page), Some(bytes)) = (p.parse::<usize>(), b64_decode(b)) {
                            let start = page * 256;
                            if start + bytes.len() <= acc.ram.len() {
                                acc.ram[start..start + bytes.len()].copy_from_slice(&bytes);
                            }
                        }
                    }
                }
                acc.cycles = cycles;
            }
            _ => {}
        }
    }
    let mut any = false;
    for (i, acc) in accs.iter().enumerate() {
        if acc.has_snap {
            bux.machines[i].restore_state(&acc.ram, &acc.cpu, acc.cycles);
            any = true;
        }
    }
    any
}

// ---------------------------------------------------------------------------
// JSON helpers (hand-built; the shapes are ours)

fn json_str(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let start = body.find(&pat)? + pat.len();
    let end = body[start..].find('"')? + start;
    Some(body[start..end].to_string())
}

fn json_num(body: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{}\":", key);
    let start = body.find(&pat)? + pat.len();
    let tail: String = body[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
    tail.parse().ok()
}

fn json_bool(body: &str, key: &str) -> Option<bool> {
    let pat = format!("\"{}\":", key);
    let start = body.find(&pat)? + pat.len();
    if body[start..].starts_with("true") { Some(true) }
    else if body[start..].starts_with("false") { Some(false) }
    else { None }
}

// ---------------------------------------------------------------------------
// the box thread: owns the Bux, the physical graph, the stream

enum Req {
    State(Sender<String>),
    Fb(usize, Sender<Vec<u8>>),
    SetPhysical(String, Option<bool>, Sender<String>),
    Key(usize, u8),
}

#[derive(Clone)]
struct Mailbox {
    tx: Sender<Req>,
}

impl Mailbox {
    fn call<T>(&self, make: impl FnOnce(Sender<T>) -> Req) -> Option<T> {
        let (tx, rx) = channel();
        self.tx.send(make(tx)).ok()?;
        rx.recv().ok()
    }
    fn state(&self) -> String {
        self.call(|tx| Req::State(tx)).unwrap_or_else(|| "{\"error\":\"box gone\"}".into())
    }
    fn fb(&self, idx: usize) -> Vec<u8> {
        self.call(|tx| Req::Fb(idx, tx)).unwrap_or_default()
    }
    fn set_physical(&self, field: &str, value: Option<bool>) -> String {
        self.call(|tx| Req::SetPhysical(field.to_string(), value, tx))
            .unwrap_or_else(|| "{\"error\":\"box gone\"}".into())
    }
    fn key(&self, idx: usize, byte: u8) {
        let _ = self.tx.send(Req::Key(idx, byte));
    }
}

struct BoxState {
    bux: Bux,
    physical: Physical,
    disk_image: Vec<u8>,
    disk_booted: bool,
    restored: bool,
    sq_up: bool,
    scroll_bytes: usize,
    stream_records: u64,
    fallback: Vec<String>,
    last_snapshot: Instant,
    last_stream: Instant,
    last_cycles: Vec<u64>,
}

impl BoxState {
    fn state_json(&mut self, cfg: &Config) -> String {
        let p = &self.physical;
        let cycles: Vec<String> = self.bux.machines.iter().map(|m| m.cycles().to_string()).collect();
        format!(
            "{{\"for\":\"{}\",\"host\":\"{}\",\"variant\":\"{}\",\"machines\":{},\"hz\":{},\
             \"physical\":{{\"power_cable\":{},\"video_cable\":{},\"box_switch\":{},\"monitor_switch\":{}}},\
             \"powered\":{},\"screen_lit\":{},\"restored\":{},\"sq\":\"{}\",\"stream_records\":{},\
             \"cycles\":[{}]}}",
            cfg.for_node, cfg.host_node, cfg.variant, MACHINES, CPU_HZ,
            p.power_cable, p.video_cable, p.box_switch, p.monitor_switch,
            p.powered(), p.screen_lit(), self.restored,
            if self.sq_up { "up" } else { "down" },
            self.stream_records, cycles.join(",")
        )
    }

    fn stream_append(&mut self, cfg: &Config, record: &str) {
        let line = format!("{}\n", record);
        if sq_post(cfg, "insert", &line) {
            self.sq_up = true;
            self.scroll_bytes += line.len();
            self.stream_records += 1;
            if !self.fallback.is_empty() {
                let held = std::mem::take(&mut self.fallback);
                for old in &held {
                    if sq_post(cfg, "insert", old) {
                        self.scroll_bytes += old.len();
                        self.stream_records += 1;
                    } else {
                        self.fallback.push(old.clone());
                    }
                }
            }
        } else {
            self.sq_up = false;
            self.fallback.push(line.clone());
            let path = format!("{}/stream-fallback.log", cfg.dir);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }

    fn snapshot_all(&mut self, cfg: &Config) {
        for i in 0..MACHINES {
            let rec = snapshot_record(&self.bux, i);
            self.stream_append(cfg, &rec);
        }
        self.last_snapshot = Instant::now();
    }

    fn set_physical(&mut self, cfg: &Config, field: &str, value: Option<bool>) -> bool {
        let cur = match self.physical.get(field) {
            Some(c) => c,
            None => return false,
        };
        let value = value.unwrap_or(!cur);
        let was_powered = self.physical.powered();
        if !self.physical.set(field, value) {
            return false;
        }
        let now_powered = self.physical.powered();
        if now_powered && !was_powered && !self.disk_booted && !self.disk_image.is_empty() {
            // First power: the launch disk goes in machine 0 and boots.
            let img = self.disk_image.clone();
            if self.bux.machines[0].insert_disk(&img) {
                self.bux.machines[0].boot_disk();
            }
            self.disk_booted = true;
            self.snapshot_all(cfg);
        }
        if !now_powered && was_powered {
            // Power yanked: flush snapshots so the phext holds the moment.
            self.snapshot_all(cfg);
        }
        true
    }

    fn stream_tick(&mut self, cfg: &Config) {
        let advanced = self.bux.machines.iter().enumerate().any(|(i, m)| m.cycles() != self.last_cycles[i]);
        if advanced {
            for i in 0..MACHINES {
                if let Some(rec) = delta_record(&mut self.bux, i) {
                    self.stream_append(cfg, &rec);
                }
            }
            for i in 0..MACHINES {
                self.last_cycles[i] = self.bux.machines[i].cycles();
            }
        }
        if self.last_snapshot.elapsed() > Duration::from_secs(60) {
            self.snapshot_all(cfg);
        }
        if self.scroll_bytes > 1_500_000 && self.sq_up {
            let mut body = String::new();
            for i in 0..MACHINES {
                body.push_str(&snapshot_record(&self.bux, i));
                body.push('\n');
            }
            if sq_post(cfg, "update", &body) {
                self.scroll_bytes = body.len();
            }
        }
    }
}

/// The most machine time one run tick may pay out after
/// a stall. Beyond this the box resyncs to wall clock
/// instead of bursting through a backlog: frame delivery
/// is latest-wins, all the way down.
const MAX_CATCHUP: Duration = Duration::from_millis(250);

/// Cycles a powered machine owes for `elapsed` of wall
/// time at `hz` × `rate` — the box's own clock, keyed to
/// nothing else.
fn cycles_due(elapsed: Duration, hz: u64, rate: f64) -> u64 {
    let secs = elapsed.min(MAX_CATCHUP).as_secs_f64();
    (hz as f64 * rate * secs) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_due_tracks_wall_clock() {
        // One 60 fps frame of wall time at 1 MHz.
        let per = cycles_due(Duration::from_micros(16_667), 1_000_000, 1.0);
        assert!((16_600..=16_700).contains(&per), "got {per}");
        // The rate multiplier scales linearly (the gate runs at 8x).
        assert_eq!(cycles_due(Duration::from_millis(100), 500_000, 8.0), 400_000);
        // No elapsed time, no cycles.
        assert_eq!(cycles_due(Duration::ZERO, 1_000_000, 1.0), 0);
    }

    #[test]
    fn cycles_due_caps_catchup() {
        // A 30 s stall pays out one bounded tick, not a burst.
        assert_eq!(cycles_due(Duration::from_secs(30), 1_000_000, 1.0), 250_000);
        assert_eq!(cycles_due(Duration::from_secs(30), 500_000, 8.0), 1_000_000);
    }
}

fn box_thread(cfg: Config, rx: Receiver<Req>) {
    let disk_image = cfg.disk.as_ref().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    if disk_image.is_empty() {
        eprintln!("bux-box: warning: no launch disk image loaded (monitor ROM only)");
    }
    let mut bux = Bux::boot_monitor();
    let restored = restore(&cfg, &mut bux);
    let n = bux.machines.len();
    let mut st = BoxState {
        bux,
        physical: Physical::default(),
        disk_image,
        disk_booted: restored, // restored machines resume; no fresh disk boot
        restored,
        sq_up: false,
        scroll_bytes: 0,
        stream_records: 0,
        fallback: Vec::new(),
        last_snapshot: Instant::now(),
        last_stream: Instant::now(),
        last_cycles: vec![0; n],
    };
    println!(
        "bux-box: station for {} hosted by {} ({} machines @ {} Hz, restored={}, disk={} bytes)",
        cfg.for_node, cfg.host_node, MACHINES, CPU_HZ, restored, st.disk_image.len()
    );
    let mut last_run = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(Req::State(reply)) => {
                let _ = reply.send(st.state_json(&cfg));
            }
            Ok(Req::Fb(idx, reply)) => {
                let fb = if idx < MACHINES { st.bux.machines[idx].screen().to_vec() } else { Vec::new() };
                let _ = reply.send(fb);
            }
            Ok(Req::SetPhysical(field, value, reply)) => {
                st.set_physical(&cfg, &field, value);
                let _ = reply.send(st.state_json(&cfg));
            }
            Ok(Req::Key(idx, byte)) => {
                if idx < MACHINES {
                    st.bux.machines[idx].key_input(byte);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if last_run.elapsed() >= Duration::from_millis(16) {
            // The box runs on wall clock, never on any
            // viewer's cadence: requests and polls sample
            // state, they never step it. Cycles owed are
            // computed from the wall time actually elapsed
            // since the last run, so a slow stream post on
            // this thread delays the machines but cannot
            // steal their time — up to the bounded catch-up
            // in cycles_due.
            let elapsed = last_run.elapsed();
            last_run = Instant::now();
            if st.physical.powered() {
                let per = cycles_due(elapsed, CPU_HZ, cfg.rate);
                if per > 0 {
                    for m in st.bux.machines.iter_mut() {
                        m.run_cycles(per);
                    }
                }
            }
        }
        if st.last_stream.elapsed() >= Duration::from_millis(500) {
            st.last_stream = Instant::now();
            st.stream_tick(&cfg);
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP + WebSocket serving

fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n",
        status, ctype, body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn handle_http(mb: &Mailbox, mut stream: TcpStream) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let mut body_start = None;
    let mut content_len = 0usize;
    loop {
        match stream.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if body_start.is_none() {
                    if let Some(pos) = find(&raw, b"\r\n\r\n") {
                        body_start = Some(pos + 4);
                        let head = String::from_utf8_lossy(&raw[..pos]).to_string();
                        content_len = head.lines().find_map(|l| {
                            let l = l.to_ascii_lowercase();
                            l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))
                        }).unwrap_or(0);
                    }
                }
                if let Some(bs) = body_start {
                    if raw.len() >= bs + content_len { break; }
                }
            }
            Err(_) => return,
        }
    }
    let head_end = body_start.unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
    let body = String::from_utf8_lossy(&raw[body_start.unwrap_or(raw.len())..]).to_string();
    let mut parts = head.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("").to_string();

    if head.to_ascii_lowercase().contains("upgrade: websocket") {
        if let Some(key) = head.lines().find_map(|l| {
            let l = l.trim();
            if l.to_ascii_lowercase().starts_with("sec-websocket-key:") {
                Some(l[18..].trim().to_string())
            } else { None }
        }) {
            let mut cat = key.clone();
            cat.push_str("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
            let accept = b64_encode(&sha1(cat.as_bytes()));
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept
            );
            if stream.write_all(resp.as_bytes()).is_ok() {
                handle_ws(mb, stream);
            }
        }
        return;
    }

    if method == "OPTIONS" {
        respond(&mut stream, "204 No Content", "text/plain", b"");
        return;
    }
    if method == "GET" && path == "/api/state" {
        let json = mb.state();
        respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        return;
    }
    if method == "GET" && path.starts_with("/api/fb64/") {
        let idx: usize = path[10..].parse().unwrap_or(usize::MAX);
        let fb = mb.fb(idx);
        if !fb.is_empty() {
            respond(&mut stream, "200 OK", "text/plain", b64_encode(&fb).as_bytes());
        } else {
            respond(&mut stream, "404 Not Found", "text/plain", b"no such machine");
        }
        return;
    }
    if method == "GET" && path.starts_with("/api/fb/") {
        let idx: usize = path[8..].parse().unwrap_or(usize::MAX);
        let fb = mb.fb(idx);
        if !fb.is_empty() {
            respond(&mut stream, "200 OK", "application/octet-stream", &fb);
        } else {
            respond(&mut stream, "404 Not Found", "text/plain", b"no such machine");
        }
        return;
    }
    if method == "POST" && path == "/api/physical" {
        let field = json_str(&body, "field").unwrap_or_default();
        let json = mb.set_physical(&field, json_bool(&body, "value"));
        respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        return;
    }
    if method == "POST" && path == "/api/key" {
        let idx = json_num(&body, "machine").unwrap_or(0) as usize;
        let byte = json_num(&body, "byte").unwrap_or(0) as u8;
        mb.key(idx, byte);
        respond(&mut stream, "200 OK", "application/json", b"{\"ok\":true}");
        return;
    }
    respond(&mut stream, "404 Not Found", "text/plain", b"not found");
}

fn ws_send_text(stream: &mut TcpStream, text: &str) -> bool {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x81);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else if payload.len() < 65536 {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame).is_ok()
}

fn ws_read_exact(stream: &mut TcpStream, buf: &mut [u8]) -> bool {
    stream.read_exact(buf).is_ok()
}

/// One WebSocket session: push state + changed framebuffers,
/// accept key / physical messages. Reader on its own thread
/// (blocking reads); the sender polls the box every 250 ms.
fn handle_ws(mb: &Mailbox, mut stream: TcpStream) {
    let mb2 = mb.clone();
    let mut read_half = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let reader = std::thread::spawn(move || loop {
        let mut h = [0u8; 2];
        if !ws_read_exact(&mut read_half, &mut h) { break; }
        let opcode = h[0] & 0x0F;
        let masked = h[1] & 0x80 != 0;
        let mut len = (h[1] & 0x7F) as u64;
        if len == 126 {
            let mut e = [0u8; 2];
            if !ws_read_exact(&mut read_half, &mut e) { break; }
            len = u16::from_be_bytes(e) as u64;
        } else if len == 127 {
            let mut e = [0u8; 8];
            if !ws_read_exact(&mut read_half, &mut e) { break; }
            len = u64::from_be_bytes(e);
        }
        let mut mask = [0u8; 4];
        if masked && !ws_read_exact(&mut read_half, &mut mask) { break; }
        let mut payload = vec![0u8; len as usize];
        if !ws_read_exact(&mut read_half, &mut payload) { break; }
        if masked {
            for i in 0..payload.len() { payload[i] ^= mask[i % 4]; }
        }
        match opcode {
            8 => break, // close
            1 => {
                let text = String::from_utf8_lossy(&payload).to_string();
                if text.contains("\"phys\"") {
                    if let Some(f) = json_str(&text, "f") {
                        mb2.set_physical(&f, json_bool(&text, "v"));
                    }
                } else if text.contains("\"key\"") {
                    let idx = json_num(&text, "m").unwrap_or(0) as usize;
                    let byte = json_num(&text, "b").unwrap_or(0) as u8;
                    mb2.key(idx, byte);
                }
            }
            _ => {}
        }
    });

    let mut last_hash: Vec<u64> = vec![0; MACHINES];
    let mut last_state = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let json = mb.state();
        if json != last_state {
            last_state = json.clone();
            if !ws_send_text(&mut stream, &format!("{{\"t\":\"state\",\"s\":{}}}", json)) { break; }
        }
        let mut dead = false;
        for i in 0..MACHINES {
            let fb = mb.fb(i);
            if fb.is_empty() { continue; }
            let mut h: u64 = 0xcbf29ce484222325;
            for b in &fb { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
            if h != last_hash[i] {
                last_hash[i] = h;
                if !ws_send_text(&mut stream, &format!("{{\"t\":\"fb\",\"m\":{},\"b64\":\"{}\"}}", i, b64_encode(&fb))) {
                    dead = true;
                    break;
                }
            }
        }
        if dead || reader.is_finished() { break; }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

// ---------------------------------------------------------------------------

fn main() {
    let cfg = parse_args();
    std::fs::create_dir_all(&cfg.dir).ok();
    let (tx, rx) = channel::<Req>();
    let mb = Mailbox { tx };
    {
        let cfg2 = cfg.clone();
        std::thread::spawn(move || box_thread(cfg2, rx));
    }
    let listener = TcpListener::bind(("0.0.0.0", cfg.port)).expect("bind box port");
    println!("bux-box: serving station for {} on :{}", cfg.for_node, cfg.port);
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            let mb2 = mb.clone();
            std::thread::spawn(move || handle_http(&mb2, stream));
        }
    }
}
