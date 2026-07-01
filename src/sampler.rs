use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    db::{Db, Measurement},
    sensor::Sensor,
};

pub fn spawn_sampler<S: Sensor + 'static>(
    mut sensor: S,
    db: Db,
    interval: Duration,
    sensor_timeout: Duration,
    low_power: bool,
    shutdown: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        if let Err(error) = sensor.start_periodic_measurement(low_power) {
            eprintln!("sensor start failed: {error:#}");
            return;
        }

        while !shutdown.load(Ordering::Relaxed) {
            match sensor.read_measurement(sensor_timeout) {
                Ok(reading) => {
                    let measurement = Measurement {
                        timestamp: unix_timestamp(),
                        co2_ppm: reading.co2_ppm,
                        temperature_c: reading.temperature_c,
                        humidity_percent: reading.humidity_percent,
                    };
                    if let Err(error) = db.insert(&measurement) {
                        eprintln!("database write failed: {error:#}");
                    }
                }
                Err(error) => eprintln!("sensor read failed: {error:#}"),
            }
            thread::sleep(interval);
        }
    })
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use anyhow::Result;

    use crate::sensor::SensorReading;

    use super::*;

    struct FakeSensor {
        readings: Mutex<Vec<SensorReading>>,
    }

    impl Sensor for FakeSensor {
        fn start_periodic_measurement(&mut self, _low_power: bool) -> Result<()> {
            Ok(())
        }

        fn read_measurement(&mut self, _timeout: Duration) -> Result<SensorReading> {
            Ok(self.readings.lock().unwrap().pop().unwrap())
        }
    }

    #[test]
    fn sampler_writes_sensor_reading() {
        let db = Db::memory().unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let handle = spawn_sampler(
            FakeSensor {
                readings: Mutex::new(vec![SensorReading {
                    co2_ppm: 600,
                    temperature_c: 20.0,
                    humidity_percent: 40.0,
                }]),
            },
            db.clone(),
            Duration::from_millis(5),
            Duration::from_secs(1),
            false,
            shutdown.clone(),
        );

        while db.current().unwrap().is_none() {
            thread::sleep(Duration::from_millis(1));
        }
        shutdown.store(true, Ordering::Relaxed);
        handle.join().unwrap();

        assert_eq!(db.current().unwrap().unwrap().co2_ppm, 600);
    }
}
