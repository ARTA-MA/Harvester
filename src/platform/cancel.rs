use anyhow::{Result, ensure};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};

type Flags = (Arc<AtomicBool>, Arc<AtomicBool>);
static FLAGS: Mutex<Option<Flags>> = Mutex::new(None);

unsafe extern "system" fn handler(event: u32) -> i32 {
    if event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT {
        return 0;
    }
    if let Ok(flags) = FLAGS.lock()
        && let Some((active, quit)) = flags.as_ref()
    {
        active.store(false, Ordering::SeqCst);
        quit.store(true, Ordering::SeqCst);
        return 1;
    }
    0
}

pub struct ConsoleCancel;
impl ConsoleCancel {
    pub fn start(active: Arc<AtomicBool>, quit: Arc<AtomicBool>) -> Result<Self> {
        let mut flags = FLAGS
            .lock()
            .map_err(|_| anyhow::anyhow!("Console cancellation lock poisoned"))?;
        ensure!(
            flags.is_none(),
            "Console cancellation handler already active"
        );
        // SAFETY: The process-lifetime callback reads only synchronized flags; Drop removes registration.
        ensure!(
            unsafe { SetConsoleCtrlHandler(Some(handler), 1) } != 0,
            "Register console cancellation handler failed"
        );
        *flags = Some((active, quit));
        Ok(Self)
    }
}
impl Drop for ConsoleCancel {
    fn drop(&mut self) {
        // SAFETY: Removes precisely the callback installed by start; no process is terminated.
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 0);
        }
        if let Ok(mut flags) = FLAGS.lock() {
            *flags = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn console_cancel_signals_scoped_runner() -> Result<()> {
        let active = Arc::new(AtomicBool::new(true));
        let quit = Arc::new(AtomicBool::new(false));
        let guard = ConsoleCancel::start(active.clone(), quit.clone())?;
        // SAFETY: Directly exercises our callback; it does not emit a global console-control event.
        assert_eq!(unsafe { handler(CTRL_C_EVENT) }, 1);
        assert!(!active.load(Ordering::SeqCst) && quit.load(Ordering::SeqCst));
        drop(guard);
        assert_eq!(unsafe { handler(CTRL_C_EVENT) }, 0);
        Ok(())
    }
}
