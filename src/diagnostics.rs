use anyhow::Result;
use serde::Serialize;
use std::{cell::RefCell, time::Instant};

#[derive(Clone, Debug, Serialize)]
pub struct Input {
    pub kind: &'static str,
    pub route: &'static str,
    pub points: Vec<[i32; 2]>,
    pub frame_size: [usize; 2],
    pub duration_ms: u64,
    pub notches: i16,
    pub delivered: bool,
    pub error: Option<String>,
}

pub enum Observation {
    Input(Instant, Input),
    Warning(String),
    Failure(String),
}

struct Observer {
    enabled: Box<dyn Fn() -> bool>,
    notify: Box<dyn Fn(Observation)>,
}
thread_local! { static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) }; }

/// Scoped to the automation worker. The dashboard can enable recording mid-session.
pub fn observe<T>(
    enabled: impl Fn() -> bool + 'static,
    observer: impl Fn(Observation) + 'static,
    work: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Observer>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OBSERVER.replace(self.0.take());
        }
    }
    let _restore = Restore(OBSERVER.replace(Some(Observer {
        enabled: Box::new(enabled),
        notify: Box::new(observer),
    })));
    work()
}

pub fn emit(event: impl FnOnce() -> Observation) {
    OBSERVER.with_borrow(|observer| {
        if let Some(observer) = observer
            && (observer.enabled)()
        {
            (observer.notify)(event());
        }
    });
}

pub fn input(
    kind: &'static str,
    route: &'static str,
    size: [usize; 2],
    points: &[[i32; 2]],
    notches: i16,
    dispatch: impl FnOnce() -> Result<bool>,
) -> Result<bool> {
    let start = Instant::now();
    let result = dispatch();
    emit(|| {
        Observation::Input(
            start,
            Input {
                kind,
                route,
                points: points.to_vec(),
                frame_size: size,
                notches,
                duration_ms: start.elapsed().as_millis() as u64,
                delivered: matches!(result, Ok(true)),
                error: result.as_ref().err().map(|e| format!("{e:#}")),
            },
        )
    });
    result
}
