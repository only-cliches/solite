use std::sync::{Arc, Condvar, Mutex, Weak};

pub(crate) struct DeviceSchedule {
    device: Arc<wgpu::Device>,
    active: Mutex<usize>,
    available: Condvar,
}

impl DeviceSchedule {
    pub(crate) fn for_device(device: &Arc<wgpu::Device>) -> Arc<Self> {
        static SCHEDULES: Mutex<Vec<Weak<DeviceSchedule>>> = Mutex::new(Vec::new());
        let mut schedules = SCHEDULES.lock().unwrap();
        schedules.retain(|schedule| schedule.strong_count() != 0);
        if let Some(schedule) = schedules
            .iter()
            .filter_map(Weak::upgrade)
            .find(|schedule| Arc::ptr_eq(&schedule.device, device))
        {
            return schedule;
        }
        let schedule = Arc::new(Self {
            device: device.clone(),
            active: Mutex::new(0),
            available: Condvar::new(),
        });
        schedules.push(Arc::downgrade(&schedule));
        schedule
    }

    pub(crate) fn enter(self: &Arc<Self>) -> Option<Submission<'_>> {
        // shortcut: throttle groups up to 32 painters, revisit when large
        // groups benefit from bounded submission on the measured backend.
        if Arc::strong_count(self) > 32 {
            return None;
        }
        let mut active = self
            .available
            .wait_while(self.active.lock().unwrap(), |active| *active >= 2)
            .unwrap();
        *active += 1;
        Some(Submission(self))
    }
}

pub(crate) struct Submission<'a>(&'a DeviceSchedule);

impl Drop for Submission<'_> {
    fn drop(&mut self) {
        *self.0.active.lock().unwrap() -= 1;
        self.0.available.notify_one();
    }
}
