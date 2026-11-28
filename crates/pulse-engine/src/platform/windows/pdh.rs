//! PDH counters: busiest GPU engine, physical disk throughput and per-core processor time.

use crate::model::Metric;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::PCWSTR;

pub struct Counters {
    query: PDH_HQUERY,
    gpu: Option<PDH_HCOUNTER>,
    read: Option<PDH_HCOUNTER>,
    write: Option<PDH_HCOUNTER>,
    cores: Option<PDH_HCOUNTER>,
    sampled: bool,
    pub core_cpu: Vec<Metric>,
}

// SAFETY: PDH query handles may be used from any thread, one caller at a time; the collector owns this exclusively.
unsafe impl Send for Counters {}

pub struct PdhSample {
    pub gpu: Metric,
    pub read: Metric,
    pub write: Metric,
}

impl Counters {
    pub fn new(include_gpu: bool) -> Self {
        let mut c = Self {
            query: PDH_HQUERY::default(),
            gpu: None,
            read: None,
            write: None,
            cores: None,
            sampled: false,
            core_cpu: Vec::new(),
        };
        // SAFETY: out-pointer references a field.
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut c.query) } != 0 {
            c.query = PDH_HQUERY::default();
            return c;
        }
        if include_gpu {
            c.gpu = c.add(r"\GPU Engine(*)\Utilization Percentage");
        }
        c.read = c.add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
        c.write = c.add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
        c.cores = c.add(r"\Processor Information(*)\% Processor Time");
        c
    }

    fn add(&self, path: &str) -> Option<PDH_HCOUNTER> {
        let path = super::wide(path);
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: path is NUL-terminated and outlives the call.
        (unsafe { PdhAddEnglishCounterW(self.query, PCWSTR(path.as_ptr()), 0, &mut counter) } == 0)
            .then_some(counter)
    }

    fn array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let mut size = 0u32;
        let mut count = 0u32;
        // SAFETY: a null buffer asks for the required size.
        let code = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None)
        };
        if code != PDH_MORE_DATA && code != 0 {
            return None;
        }
        for _ in 0..3 {
            if size == 0 || size > 4 * 1024 * 1024 {
                return None;
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let allocated = buffer.len() * 8;
            // SAFETY: buffer has at least `size` bytes and is 8-byte aligned.
            let code = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(buffer.as_mut_ptr().cast()),
                )
            };
            if code == PDH_MORE_DATA {
                continue;
            }
            let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if code != 0 || count as usize > allocated / item {
                return None;
            }
            // SAFETY: PDH wrote `count` items at the start of the buffer; names point into the same buffer.
            let items = unsafe {
                std::slice::from_raw_parts(
                    buffer.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                    count as usize,
                )
            };
            let values = items
                .iter()
                .filter_map(|i| {
                    // SAFETY: the union member read matches PDH_FMT_DOUBLE.
                    let value = unsafe { i.FmtValue.Anonymous.doubleValue };
                    (i.FmtValue.CStatus <= 1 && value.is_finite()).then(|| {
                        (
                            unsafe { super::pwstr(i.szName) }.unwrap_or_else(|| "unknown".into()),
                            value,
                        )
                    })
                })
                .collect();
            return Some(values);
        }
        None
    }

    fn single(counter: PDH_HCOUNTER) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: out-pointer references a local; the union member read matches PDH_FMT_DOUBLE.
        unsafe {
            if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) != 0 {
                return None;
            }
            let v = value.Anonymous.doubleValue;
            (value.CStatus <= 1 && v.is_finite()).then_some(v)
        }
    }

    pub fn sample(&mut self, valid_interval: bool) -> PdhSample {
        // SAFETY: the query handle is valid or null (then the call fails).
        let ok = !self.query.is_invalid() && unsafe { PdhCollectQueryData(self.query) } == 0;
        let ready = ok && self.sampled && valid_interval;
        self.core_cpu = Vec::new();
        if ready && let Some(cores) = self.cores.and_then(Self::array) {
            self.core_cpu = cores
                .into_iter()
                .filter(|(name, _)| !name.to_lowercase().contains("_total"))
                .map(|(name, v)| {
                    Metric::available(v.clamp(0.0, 100.0), "%", format!("PDH processor {name}"))
                })
                .collect();
        }
        let warming = !self.sampled || !valid_interval;
        let make = |counter: Option<PDH_HCOUNTER>, gpu: bool| {
            let (unit, source) = if gpu {
                ("%", "PDH busiest GPU engine (not sum of engines)")
            } else {
                ("B/s", "PDH all physical disks")
            };
            let Some(counter) = counter else {
                return Metric::new(None, unit, source, "unsupported");
            };
            if !ready {
                return Metric::new(
                    None,
                    unit,
                    source,
                    if warming { "warming up" } else { "unavailable" },
                );
            }
            let value = if gpu {
                Self::array(counter).filter(|v| !v.is_empty()).map(|v| {
                    v.iter()
                        .map(|x| x.1)
                        .fold(f64::MIN, f64::max)
                        .clamp(0.0, 100.0)
                })
            } else {
                Self::single(counter).map(|v| v.max(0.0))
            };
            match value {
                Some(v) => Metric::available(v, unit, source),
                None => Metric::new(None, unit, source, "unavailable"),
            }
        };
        let result = PdhSample {
            gpu: make(self.gpu, true),
            read: make(self.read, false),
            write: make(self.write, false),
        };
        self.sampled = ok;
        result
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            // SAFETY: the query was opened by PdhOpenQueryW and is closed once.
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}
