use std::time::Duration;

use anyhow::Result;

#[derive(Debug, Clone, PartialEq)]
pub struct SensorReading {
    pub co2_ppm: u16,
    pub temperature_c: f64,
    pub humidity_percent: f64,
}

pub trait Sensor: Send {
    fn start_periodic_measurement(&mut self, low_power: bool) -> Result<()>;
    fn read_measurement(&mut self, timeout: Duration) -> Result<SensorReading>;
}

pub fn decode_measurement(words: [u16; 3]) -> SensorReading {
    SensorReading {
        co2_ppm: words[0],
        temperature_c: -45.0 + 175.0 * f64::from(words[1]) / 65536.0,
        humidity_percent: 100.0 * f64::from(words[2]) / 65536.0,
    }
}

pub fn crc8(data: &[u8]) -> u8 {
    let mut result = 0xFFu8;
    for byte in data {
        result ^= *byte;
        for _ in 0..8 {
            if result & 0x80 != 0 {
                result = (result << 1) ^ 0x31;
            } else {
                result <<= 1;
            }
        }
    }
    result
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{thread, time::Instant};

    use anyhow::{anyhow, Context, Result};
    use i2cdev::{
        core::I2CDevice,
        linux::{LinuxI2CDevice, LinuxI2CError},
    };

    use super::{crc8, decode_measurement, Sensor, SensorReading};
    use std::time::Duration;

    const DATA_READY: u16 = 0xE4B8;
    const STOP_PERIODIC_MEASUREMENT: u16 = 0x3F86;
    const START_PERIODIC_MEASUREMENT: u16 = 0x21B1;
    const START_LOW_POWER_PERIODIC_MEASUREMENT: u16 = 0x21AC;
    const READ_MEASUREMENT: u16 = 0xEC05;

    pub struct Scd4xSensor {
        dev: LinuxI2CDevice,
    }

    impl Scd4xSensor {
        pub fn new(bus: u8, address: u16) -> Result<Self> {
            let path = format!("/dev/i2c-{bus}");
            let dev = LinuxI2CDevice::new(path, address)
                .with_context(|| format!("open SCD4x at i2c address 0x{address:02x}"))?;
            Ok(Self { dev })
        }

        fn command(&mut self, command: u16) -> Result<()> {
            self.dev
                .write(&command.to_be_bytes())
                .map_err(convert_error)
        }

        fn read_words(&mut self, command: u16, words: usize, delay: Duration) -> Result<Vec<u16>> {
            self.command(command)?;
            thread::sleep(delay);

            let mut bytes = vec![0u8; words * 3];
            self.dev.read(&mut bytes).map_err(convert_error)?;

            let mut result = Vec::with_capacity(words);
            for chunk in bytes.chunks_exact(3) {
                let data = [chunk[0], chunk[1]];
                if crc8(&data) != chunk[2] {
                    return Err(anyhow!("SCD4x invalid CRC8 in response"));
                }
                result.push(u16::from_be_bytes(data));
            }
            Ok(result)
        }

        fn data_ready(&mut self) -> Result<bool> {
            let response = self.read_words(DATA_READY, 1, Duration::from_millis(1))?;
            Ok((response[0] & 0x07FF) != 0)
        }
    }

    impl Sensor for Scd4xSensor {
        fn start_periodic_measurement(&mut self, low_power: bool) -> Result<()> {
            self.command(STOP_PERIODIC_MEASUREMENT)?;
            thread::sleep(Duration::from_millis(500));
            if low_power {
                self.command(START_LOW_POWER_PERIODIC_MEASUREMENT)
            } else {
                self.command(START_PERIODIC_MEASUREMENT)
            }
        }

        fn read_measurement(&mut self, timeout: Duration) -> Result<SensorReading> {
            let started = Instant::now();
            while !self.data_ready()? {
                if started.elapsed() > timeout {
                    return Err(anyhow!("timeout waiting for SCD4x data ready"));
                }
                thread::sleep(Duration::from_millis(100));
            }

            let words = self.read_words(READ_MEASUREMENT, 3, Duration::from_millis(1))?;
            Ok(decode_measurement([words[0], words[1], words[2]]))
        }
    }

    fn convert_error(error: LinuxI2CError) -> anyhow::Error {
        anyhow!(error)
    }
}

#[cfg(not(target_os = "linux"))]
mod non_linux {
    use anyhow::{bail, Result};
    use std::time::Duration;

    use super::{Sensor, SensorReading};

    pub struct Scd4xSensor;

    impl Scd4xSensor {
        pub fn new(_bus: u8, _address: u16) -> Result<Self> {
            bail!("SCD4x I2C access is only supported on Linux")
        }
    }

    impl Sensor for Scd4xSensor {
        fn start_periodic_measurement(&mut self, _low_power: bool) -> Result<()> {
            bail!("SCD4x I2C access is only supported on Linux")
        }

        fn read_measurement(&mut self, _timeout: Duration) -> Result<SensorReading> {
            bail!("SCD4x I2C access is only supported on Linux")
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::Scd4xSensor;
#[cfg(not(target_os = "linux"))]
pub use non_linux::Scd4xSensor;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_scd4x_reference_algorithm() {
        assert_eq!(crc8(&[0xbe, 0xef]), 0x92);
    }

    #[test]
    fn converts_raw_words_to_human_units() {
        let reading = decode_measurement([500, 0x6666, 0x8000]);

        assert_eq!(reading.co2_ppm, 500);
        assert!((reading.temperature_c - 25.0).abs() < 0.01);
        assert!((reading.humidity_percent - 50.0).abs() < 0.01);
    }
}
