//! Processor, memory, graphics card and network use, read from the same
//! Windows counters as Task Manager. Only runs while something shows them.

use kit::win::{H, wide};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perf {
    pub cpu: u8,
    pub memory: u8,
    /// None when Windows has no counter for it.
    pub gpu: Option<u8>,
    /// Bytes per second.
    pub down: u64,
    pub up: u64,
}

#[repr(C)]
struct Named {
    name: *const u16,
    status: u32,
    value: f64,
}
#[repr(C)]
#[derive(Default)]
struct MemoryStatus {
    size: u32,
    load: u32,
    rest: [u64; 7],
}

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(source: *const u16, user: usize, q: *mut H) -> i32;
    fn PdhAddEnglishCounterW(q: H, path: *const u16, user: usize, c: *mut H) -> i32;
    fn PdhCollectQueryData(q: H) -> i32;
    fn PdhGetFormattedCounterArrayW(c: H, format: u32, size: *mut u32, n: *mut u32, out: *mut Named) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(m: *mut MemoryStatus) -> i32;
}

struct Reader {
    query: H,
    counters: [H; 4],
}

impl Reader {
    fn new() -> Self {
        let mut r = Self { query: 0, counters: [0; 4] };
        // SAFETY: strings outlive the calls; a counter that fails stays 0.
        unsafe {
            PdhOpenQueryW(std::ptr::null(), 0, &mut r.query);
            let paths = [r"\Processor Information(_Total)\% Processor Utility", r"\GPU Engine(*)\Utilization Percentage", r"\Network Interface(*)\Bytes Received/sec", r"\Network Interface(*)\Bytes Sent/sec"];
            for (c, p) in r.counters.iter_mut().zip(paths) {
                PdhAddEnglishCounterW(r.query, wide(p).as_ptr(), 0, c);
            }
            // Speeds are the difference between two readings.
            PdhCollectQueryData(r.query);
        }
        r
    }

    fn values(&self, c: H) -> Vec<(String, f64)> {
        if c == 0 {
            return vec![];
        }
        let (mut size, mut n) = (0, 0);
        // SAFETY: the buffer is as large as Windows asked for, aligned for
        // the entries at its start; the names point into the same buffer.
        unsafe {
            PdhGetFormattedCounterArrayW(c, 0x200, &mut size, &mut n, std::ptr::null_mut());
            let mut b = vec![0u64; size as usize / 8 + 1];
            size = b.len() as u32 * 8;
            if PdhGetFormattedCounterArrayW(c, 0x200, &mut size, &mut n, b.as_mut_ptr().cast()) != 0 {
                return vec![];
            }
            let all = std::slice::from_raw_parts(b.as_ptr() as *const Named, n as usize);
            all.iter()
                .filter(|v| v.status <= 1)
                .map(|v| {
                    let len = (0..).take_while(|i| *v.name.add(*i) != 0).count();
                    (String::from_utf16_lossy(std::slice::from_raw_parts(v.name, len)), v.value)
                })
                .collect()
        }
    }

    fn read(&self) -> Perf {
        // SAFETY: plain calls with live locals.
        let memory = unsafe {
            PdhCollectQueryData(self.query);
            let mut m = MemoryStatus { size: size_of::<MemoryStatus>() as u32, ..Default::default() };
            GlobalMemoryStatusEx(&mut m);
            m.load.min(100) as u8
        };
        let most = |v: Vec<(String, f64)>| v.into_iter().fold(0.0, |a: f64, b| a.max(b.1)) as u64;
        let gpu = self.values(self.counters[1]);
        Perf {
            cpu: most(self.values(self.counters[0])).min(100) as u8,
            memory,
            gpu: (!gpu.is_empty()).then(|| busiest(&gpu)),
            // The busiest adapter: virtual ones repeat the real one's traffic.
            down: most(self.values(self.counters[2])),
            up: most(self.values(self.counters[3])),
        }
    }
}

/// Each program has its own entry per part of the card. Like Task Manager,
/// this adds up the programs and shows the part that is busiest.
fn busiest(v: &[(String, f64)]) -> u8 {
    let mut parts: HashMap<&str, f64> = HashMap::new();
    for (name, value) in v {
        *parts.entry(name.find("luid").map_or(name, |i| &name[i..])).or_default() += value;
    }
    parts.values().fold(0.0, |a: f64, b| a.max(*b)).round().min(100.0) as u8
}

pub fn speed(n: u64) -> String {
    match n as f64 / 1024.0 {
        k if k < 1.0 => "0K".into(),
        k if k < 1000.0 => format!("{k:.0}K"),
        k if k < 10240.0 => format!("{:.1}M", k / 1024.0),
        k => format!("{:.0}M", k / 1024.0),
    }
}

#[derive(Default)]
pub struct Meter {
    on: Option<Arc<AtomicBool>>,
    last: Arc<Mutex<Perf>>,
}

impl Meter {
    pub fn want(&mut self, on: bool) {
        if on == self.on.is_some() {
            return;
        }
        if let Some(old) = self.on.take() {
            old.store(false, Ordering::Relaxed);
        }
        if on {
            let flag = Arc::new(AtomicBool::new(true));
            let last = self.last.clone();
            self.on = Some(flag.clone());
            std::thread::spawn(move || {
                let r = Reader::new();
                while flag.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1500));
                    let p = r.read();
                    if let Ok(mut l) = last.lock() {
                        *l = p;
                    }
                }
                // SAFETY: ends the query with everything in it.
                unsafe { PdhCloseQuery(r.query) };
            });
        }
    }
    pub fn read(&self) -> Perf {
        self.last.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhCloseQuery(q: H) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_work_and_add_up() {
        let e = |n: &str, v| (n.to_owned(), v);
        assert_eq!(busiest(&[e("pid_1_luid_0_eng_0_3D", 20.0), e("pid_2_luid_0_eng_0_3D", 15.4), e("pid_1_luid_0_eng_1_Copy", 30.0)]), 35);
        assert_eq!((speed(0), speed(300_000), speed(2_000_000), speed(50_000_000)), ("0K".into(), "293K".into(), "1.9M".into(), "48M".into()));
        let r = Reader::new();
        std::thread::sleep(Duration::from_millis(300));
        let p = r.read();
        assert!(p.memory > 1 && p.memory <= 100, "{p:?}");
        assert!(r.counters.iter().all(|c| *c != 0));
        assert!(!r.values(r.counters[0]).is_empty() && !r.values(r.counters[2]).is_empty());
    }
}
