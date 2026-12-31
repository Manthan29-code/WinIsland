//! Shared bounded worker pools (`Cpu` and `Io`) built on Tauri's blocking
//! runtime with `tokio::sync::Semaphore` limits and a 2-second auto-scaler.
//!
//! Window/fullscreen detection stays on its own single dedicated thread in
//! `window.rs` and is never scaled.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const MAX_QUEUE: usize = 128;
const SCALE_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const SCALE_UP_STREAK: u32 = 3;
const SCALE_DOWN_STREAK: u32 = 15; // 15 * 2s = 30s
const CPU_SCALE_UP_CEILING: f64 = 70.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    #[allow(dead_code)]
    Cpu,
    Io,
}

struct Group {
    name: &'static str,
    sem: Arc<Semaphore>,
    limit: AtomicUsize,
    waiting: AtomicUsize,
    queued: AtomicUsize,
    min: usize,
    max: usize,
    #[allow(clippy::disallowed_methods)]
    inflight: Mutex<HashSet<String>>,
}

impl Group {
    fn new(name: &'static str, min: usize, start: usize, max: usize) -> Self {
        let start = start.clamp(min, max);
        Self {
            name,
            sem: Arc::new(Semaphore::new(start)),
            limit: AtomicUsize::new(start),
            waiting: AtomicUsize::new(0),
            queued: AtomicUsize::new(0),
            min,
            max,
            inflight: Mutex::new(HashSet::new()),
        }
    }

    fn try_enter_queue(&self, dedup_key: Option<&str>) -> Result<Option<String>, String> {
        if let Some(key) = dedup_key {
            #[allow(clippy::disallowed_methods)]
            let mut set = self.inflight.lock().unwrap();
            if set.contains(key) {
                return Err(format!("{}: duplicate job '{key}' merged", self.name));
            }
            let q = self.queued.load(Ordering::Relaxed);
            if q >= MAX_QUEUE {
                return Err(format!("{}: queue full ({MAX_QUEUE})", self.name));
            }
            set.insert(key.to_string());
            self.queued.fetch_add(1, Ordering::Relaxed);
            return Ok(Some(key.to_string()));
        }
        let q = self.queued.load(Ordering::Relaxed);
        if q >= MAX_QUEUE {
            return Err(format!("{}: queue full ({MAX_QUEUE})", self.name));
        }
        self.queued.fetch_add(1, Ordering::Relaxed);
        Ok(None)
    }

    fn leave_queue(&self, key: Option<&str>) {
        self.queued.fetch_sub(1, Ordering::Relaxed);
        if let Some(k) = key {
            #[allow(clippy::disallowed_methods)]
            let mut set = self.inflight.lock().unwrap();
            set.remove(k);
        }
    }
}

pub struct Pools {
    cpu: Arc<Group>,
    io: Arc<Group>,
}

static POOLS: OnceLock<Pools> = OnceLock::new();

fn core_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
}

pub fn pools() -> &'static Pools {
    POOLS.get_or_init(|| {
        let cores = core_count();
        let cpu_min = 1;
        let cpu_max = cores.saturating_sub(1).max(1);
        let cpu_start = (cores / 2).max(1).min(cpu_max);
        Pools {
            cpu: Arc::new(Group::new("cpu", cpu_min, cpu_start, cpu_max)),
            io: Arc::new(Group::new("io", 2, 4, 16)),
        }
    })
}

fn group(kind: JobKind) -> &'static Arc<Group> {
    let p = pools();
    match kind {
        JobKind::Cpu => &p.cpu,
        JobKind::Io => &p.io,
    }
}

/// Runs a blocking job on the shared blocking pool under the semaphore for `kind`.
pub async fn run<F, R>(kind: JobKind, dedup_key: Option<&str>, f: F) -> Result<R, String>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let g = group(kind);
    let owned_key = g.try_enter_queue(dedup_key)?;
    g.waiting.fetch_add(1, Ordering::Relaxed);
    let permit: Result<OwnedSemaphorePermit, _> = g.sem.clone().acquire_owned().await;
    g.waiting.fetch_sub(1, Ordering::Relaxed);

    let Ok(permit) = permit else {
        g.leave_queue(owned_key.as_deref());
        return Err(format!("{}: semaphore closed", g.name));
    };

    let g_ref = Arc::clone(g);
    let res = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let out = f();
        g_ref.leave_queue(owned_key.as_deref());
        out
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(res)
}

/// Dispatches a fire-and-forget job onto the shared bounded pool.
pub fn dispatch<F>(kind: JobKind, dedup_key: Option<String>, f: F)
where
    F: FnOnce() + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let _ = run(kind, dedup_key.as_deref(), f).await;
    });
}

#[cfg(windows)]
fn system_cpu_pct() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    static PREV_IDLE: AtomicU64 = AtomicU64::new(0);
    static PREV_TOTAL: AtomicU64 = AtomicU64::new(0);

    let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    let (mut idle, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
        return 0.0;
    }
    let idle = to_u64(idle);
    let total = to_u64(kernel).saturating_add(to_u64(user));
    let prev_idle = PREV_IDLE.swap(idle, Ordering::Relaxed);
    let prev_total = PREV_TOTAL.swap(total, Ordering::Relaxed);
    if prev_total == 0 || total <= prev_total {
        return 0.0;
    }
    let dt = (total - prev_total) as f64;
    let di = idle.saturating_sub(prev_idle) as f64;
    ((dt - di) / dt * 100.0).clamp(0.0, 100.0)
}

#[cfg(not(windows))]
fn system_cpu_pct() -> f64 {
    0.0
}

struct ScaleState {
    wait_streak: u32,
    idle_streak: u32,
}

fn step_group(g: &Arc<Group>, st: &mut ScaleState, sys_cpu: Option<f64>) {
    let waiting = g.waiting.load(Ordering::Relaxed);
    if waiting > 0 {
        st.wait_streak += 1;
        st.idle_streak = 0;
        let cur = g.limit.load(Ordering::Relaxed);
        let cpu_ok = sys_cpu.is_none_or(|c| c < CPU_SCALE_UP_CEILING);
        if st.wait_streak >= SCALE_UP_STREAK && cur < g.max && cpu_ok {
            g.sem.add_permits(1);
            let next = g.limit.fetch_add(1, Ordering::Relaxed) + 1;
            st.wait_streak = 0;
            eprintln!(
                "[workers] scale up {}: {} -> {} (waiting={waiting})",
                g.name, cur, next
            );
        }
    } else {
        st.wait_streak = 0;
        st.idle_streak += 1;
        let cur = g.limit.load(Ordering::Relaxed);
        if st.idle_streak >= SCALE_DOWN_STREAK
            && cur > g.min
            && let Ok(permit) = g.sem.clone().try_acquire_owned()
        {
            permit.forget();
            let next = g.limit.fetch_sub(1, Ordering::Relaxed) - 1;
            st.idle_streak = 0;
            eprintln!("[workers] scale down {}: {} -> {}", g.name, cur, next);
        }
    }
}

/// Starts the single 2-second auto-scaling controller task.
pub fn start_controller() {
    let _ = pools();
    tauri::async_runtime::spawn(async {
        let mut ticker = tokio::time::interval(SCALE_CHECK_INTERVAL);
        let mut cpu_st = ScaleState {
            wait_streak: 0,
            idle_streak: 0,
        };
        let mut io_st = ScaleState {
            wait_streak: 0,
            idle_streak: 0,
        };
        loop {
            ticker.tick().await;
            let sys_cpu = system_cpu_pct();
            let p = pools();
            step_group(&p.cpu, &mut cpu_st, Some(sys_cpu));
            step_group(&p.io, &mut io_st, None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_up_and_bounds_work_under_sustained_load() {
        let g = Arc::new(Group::new("io", 2, 4, 16));
        let mut st = ScaleState {
            wait_streak: 0,
            idle_streak: 0,
        };

        // Saturate all 4 starting permits and mark a job waiting.
        let mut held: Vec<OwnedSemaphorePermit> = (0..4)
            .map(|_| g.sem.clone().try_acquire_owned().unwrap())
            .collect();
        g.waiting.store(1, Ordering::Relaxed);

        // 2 checks are not enough to scale up.
        step_group(&g, &mut st, None);
        step_group(&g, &mut st, None);
        assert_eq!(g.limit.load(Ordering::Relaxed), 4);

        // 3rd consecutive waiting check scales up 4 -> 5 and adds 1 permit.
        step_group(&g, &mut st, None);
        assert_eq!(g.limit.load(Ordering::Relaxed), 5);
        held.push(g.sem.clone().try_acquire_owned().unwrap());

        // Sustained load scales up to max (16) and never exceeds it.
        for _ in 0..(12 * SCALE_UP_STREAK) {
            step_group(&g, &mut st, None);
            if let Ok(p) = g.sem.clone().try_acquire_owned() {
                held.push(p);
            }
        }
        assert_eq!(g.limit.load(Ordering::Relaxed), 16);

        // CPU pool refuses to scale up when system CPU >= 70%.
        let cpu = Arc::new(Group::new("cpu", 1, 2, 4));
        let mut cpu_st = ScaleState {
            wait_streak: 0,
            idle_streak: 0,
        };
        cpu.waiting.store(1, Ordering::Relaxed);
        for _ in 0..SCALE_UP_STREAK {
            step_group(&cpu, &mut cpu_st, Some(85.0));
        }
        assert_eq!(cpu.limit.load(Ordering::Relaxed), 2);
        for _ in 0..SCALE_UP_STREAK {
            step_group(&cpu, &mut cpu_st, Some(40.0));
        }
        assert_eq!(cpu.limit.load(Ordering::Relaxed), 3);

        // When idle, permits are reclaimed back down to min (2) and never below.
        drop(held);
        g.waiting.store(0, Ordering::Relaxed);
        for _ in 0..(15 * SCALE_DOWN_STREAK) {
            step_group(&g, &mut st, None);
        }
        assert_eq!(g.limit.load(Ordering::Relaxed), 2);
    }
}
