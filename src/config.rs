use std::{collections::HashMap, env, path::PathBuf, time::Duration};

use anyhow::{Context, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub poll_interval: Duration,
    pub sensor_timeout: Duration,
    pub port: u16,
    pub i2c_bus: u8,
    pub i2c_address: u16,
    pub database_path: PathBuf,
    pub low_power: bool,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        dotenvy::dotenv().ok();
        let cli = CliArgs::parse(env::args().skip(1))?;
        Self::from_lookup_and_cli(|key| env::var(key).ok(), &cli)
    }

    pub fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> Result<Self> {
        Self::from_lookup_and_cli(&mut lookup, &CliArgs::default())
    }

    fn from_lookup_and_cli(
        mut lookup: impl FnMut(&str) -> Option<String>,
        cli: &CliArgs,
    ) -> Result<Self> {
        Ok(Self {
            poll_interval: Duration::from_secs(parse_u64(
                cli.value("POLL_INTERVAL_SECONDS", &mut lookup),
                30,
                "POLL_INTERVAL_SECONDS",
            )?),
            sensor_timeout: Duration::from_secs(parse_u64(
                cli.value("SENSOR_TIMEOUT_SECONDS", &mut lookup),
                10,
                "SENSOR_TIMEOUT_SECONDS",
            )?),
            port: parse_u16(cli.value("PORT", &mut lookup), 8080, "PORT")?,
            i2c_bus: parse_u8(cli.value("I2C_BUS", &mut lookup), 1, "I2C_BUS")?,
            i2c_address: parse_u16(cli.value("I2C_ADDRESS", &mut lookup), 0x62, "I2C_ADDRESS")?,
            database_path: PathBuf::from(
                cli.value("DATABASE_PATH", &mut lookup)
                    .unwrap_or_else(|| "luft-control.sqlite3".to_string()),
            ),
            low_power: parse_bool(cli.value("LOW_POWER", &mut lookup), false, "LOW_POWER")?,
        })
    }
}

#[derive(Debug, Default)]
struct CliArgs {
    values: HashMap<&'static str, String>,
}

impl CliArgs {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut values = HashMap::new();
        let mut args = args.into_iter().peekable();

        while let Some(arg) = args.next() {
            if arg == "--help" || arg == "-h" {
                print_help_and_exit();
            }

            if arg == "--low-power" {
                values.insert("LOW_POWER", "true".to_string());
                continue;
            }
            if arg == "--no-low-power" {
                values.insert("LOW_POWER", "false".to_string());
                continue;
            }

            let (name, inline_value) = arg
                .strip_prefix("--")
                .and_then(|arg| {
                    arg.split_once('=')
                        .map_or(Some((arg, None)), |(name, value)| Some((name, Some(value))))
                })
                .with_context(|| format!("unknown argument {arg}"))?;
            let key = cli_key(name).with_context(|| format!("unknown argument --{name}"))?;
            let value = match inline_value {
                Some(value) => value.to_string(),
                None => args
                    .next()
                    .with_context(|| format!("missing value for --{name}"))?,
            };
            values.insert(key, value);
        }

        Ok(Self { values })
    }

    fn value(
        &self,
        key: &'static str,
        lookup: &mut impl FnMut(&str) -> Option<String>,
    ) -> Option<String> {
        self.values.get(key).cloned().or_else(|| lookup(key))
    }
}

fn cli_key(name: &str) -> Option<&'static str> {
    match name {
        "poll-interval-seconds" => Some("POLL_INTERVAL_SECONDS"),
        "sensor-timeout-seconds" => Some("SENSOR_TIMEOUT_SECONDS"),
        "port" => Some("PORT"),
        "i2c-bus" => Some("I2C_BUS"),
        "i2c-address" => Some("I2C_ADDRESS"),
        "database-path" => Some("DATABASE_PATH"),
        "low-power" => Some("LOW_POWER"),
        _ => None,
    }
}

fn print_help_and_exit() -> ! {
    println!(
        "Usage: luft-control [options]\n\
         \n\
         Options:\n\
           --poll-interval-seconds N\n\
           --sensor-timeout-seconds N\n\
           --port N\n\
           --i2c-bus N\n\
           --i2c-address N        decimal or hex, for example 0x62\n\
           --database-path PATH\n\
           --low-power true|false\n\
           --low-power            shortcut for true\n\
           --no-low-power         shortcut for false"
    );
    std::process::exit(0);
}

fn parse_u64(value: Option<String>, default: u64, name: &str) -> Result<u64> {
    value
        .as_deref()
        .map(parse_int)
        .transpose()
        .with_context(|| format!("invalid {name}"))?
        .map(|value| value as u64)
        .map_or(Ok(default), Ok)
}

fn parse_u16(value: Option<String>, default: u16, name: &str) -> Result<u16> {
    let parsed = value
        .as_deref()
        .map(parse_int)
        .transpose()
        .with_context(|| format!("invalid {name}"))?;
    parsed.map_or(Ok(default), |value| {
        u16::try_from(value).with_context(|| format!("{name} out of range"))
    })
}

fn parse_u8(value: Option<String>, default: u8, name: &str) -> Result<u8> {
    let parsed = value
        .as_deref()
        .map(parse_int)
        .transpose()
        .with_context(|| format!("invalid {name}"))?;
    parsed.map_or(Ok(default), |value| {
        u8::try_from(value).with_context(|| format!("{name} out of range"))
    })
}

fn parse_int(value: &str) -> Result<u64> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        Ok(u64::from_str_radix(hex, 16)?)
    } else {
        Ok(value.parse()?)
    }
}

fn parse_bool(value: Option<String>, default: bool, name: &str) -> Result<bool> {
    match value.as_deref() {
        None => Ok(default),
        Some("1" | "true" | "TRUE" | "yes" | "YES" | "on" | "ON") => Ok(true),
        Some("0" | "false" | "FALSE" | "no" | "NO" | "off" | "OFF") => Ok(false),
        Some(_) => anyhow::bail!("invalid {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_i2c_address() {
        let config = Config::from_lookup(|key| match key {
            "I2C_ADDRESS" => Some("0x62".to_string()),
            "PORT" => Some("9090".to_string()),
            _ => None,
        })
        .unwrap();

        assert_eq!(config.i2c_address, 0x62);
        assert_eq!(config.port, 9090);
        assert_eq!(config.poll_interval, Duration::from_secs(30));
    }

    #[test]
    fn cli_overrides_env() {
        let cli = CliArgs::parse([
            "--port".to_string(),
            "4444".to_string(),
            "--database-path=/tmp/luft.sqlite3".to_string(),
            "--low-power".to_string(),
        ])
        .unwrap();
        let config = Config::from_lookup_and_cli(
            |key| match key {
                "PORT" => Some("8080".to_string()),
                "DATABASE_PATH" => Some("env.sqlite3".to_string()),
                "LOW_POWER" => Some("false".to_string()),
                _ => None,
            },
            &cli,
        )
        .unwrap();

        assert_eq!(config.port, 4444);
        assert_eq!(config.database_path, PathBuf::from("/tmp/luft.sqlite3"));
        assert!(config.low_power);
    }

    #[test]
    fn cli_rejects_unknown_arguments() {
        let error = CliArgs::parse(["--wat".to_string()]).unwrap_err();
        assert!(error.to_string().contains("unknown argument --wat"));
    }
}
