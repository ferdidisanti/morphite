//! How busy the PC is: processor and memory.

use super::state::file_size;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Default, Clone, PartialEq)]
pub struct Usage {
    /// Idle time and total time of all processor cores since Windows started.
    times: (u64, u64),
    /// Percent of the processor in use since the last reading. `None` until the second reading.
    pub cpu: Option<u32>,
    /// Bytes of memory in use, and all of it.
    pub memory: (u64, u64),
}

impl Usage {
    /// Reads the numbers again. Returns true if the window would show something else.
    pub fn refresh(&mut self) -> bool {
        let old = (self.cpu, self.memory_text());
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        // The kernel time includes the idle time.
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
            let now = (ticks(idle), ticks(kernel) + ticks(user));
            if self.times.1 > 0 {
                self.cpu = busy(self.times, now).or(self.cpu);
            }
            self.times = now;
        }
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            self.memory = (memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys), memory.ullTotalPhys);
        }
        old != (self.cpu, self.memory_text())
    }

    pub fn memory_text(&self) -> String {
        used_of(self.memory.0, self.memory.1)
    }
}

/// The used and the total size, such as "11.8 GB / 31.7 GB".
pub fn used_of(used: u64, total: u64) -> String {
    format!("{} / {}", file_size(used), file_size(total))
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// Percent of the time between two readings in which the processor worked.
fn busy(old: (u64, u64), now: (u64, u64)) -> Option<u32> {
    let all = now.1.checked_sub(old.1).filter(|t| *t > 0)?;
    let idle = now.0.saturating_sub(old.0).min(all);
    Some(((all - idle) as f64 * 100.0 / all as f64).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_percent() {
        assert_eq!(busy((100, 200), (175, 300)), Some(25));
        assert_eq!(busy((100, 200), (100, 300)), Some(100));
        assert_eq!(busy((100, 200), (250, 300)), Some(0));
        assert_eq!(busy((100, 200), (100, 200)), None);
    }

    #[test]
    fn reads_this_pc() {
        let mut usage = Usage::default();
        usage.refresh();
        assert_eq!(usage.cpu, None);
        assert!(usage.memory.0 > 0 && usage.memory.0 < usage.memory.1);
    }
}
