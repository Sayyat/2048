//! Opt-in call-tree timings for the standalone solver harness.
use std::{cell::RefCell, collections::BTreeMap, time::Instant};
#[derive(Default)]
struct Data {
    stack: Vec<u64>,
    values: BTreeMap<&'static str, (u64, u64, u64)>,
}
thread_local! {static DATA:RefCell<Data>=RefCell::new(Data::default());}
pub(super) struct Scope {
    name: &'static str,
    start: Instant,
}
pub(super) fn enter(name: &'static str) -> Scope {
    DATA.with(|d| d.borrow_mut().stack.push(0));
    Scope {
        name,
        start: Instant::now(),
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        let nanos = self.start.elapsed().as_nanos() as u64;
        DATA.with(|data| {
            let mut data = data.borrow_mut();
            let child = data.stack.pop().unwrap();
            if let Some(parent) = data.stack.last_mut() {
                *parent += nanos;
            }
            let entry = data.values.entry(self.name).or_default();
            entry.0 += 1;
            entry.1 += nanos;
            entry.2 += nanos.saturating_sub(child);
        });
    }
}
pub fn report() -> serde_json::Value {
    DATA.with(|d|serde_json::Value::Array(d.borrow().values.iter().map(|(name,(calls,total,exclusive))|
        serde_json::json!({"name":name,"calls":calls,"inclusive_seconds":*total as f64/1e9,"exclusive_seconds":*exclusive as f64/1e9})).collect()))
}
