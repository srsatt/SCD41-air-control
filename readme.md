## luft-control

Tiny Rust app for Pimoroni/Sensirion SCD41 CO2, temperature, humidity readings.

Reference protocol: Pimoroni `scd4x-python` uses I2C address `0x62`, starts periodic measurement with `0x21B1`, polls data-ready with `0xE4B8`, reads measurement with `0xEC05`, checks CRC8 polynomial `0x31`, then converts:

- `co2_ppm = raw[0]`
- `temperature_c = -45 + 175 * raw[1] / 65536`
- `humidity_percent = 100 * raw[2] / 65536`

### Config

Copy `.env.example` to `.env`.

```sh
POLL_INTERVAL_SECONDS=30
SENSOR_TIMEOUT_SECONDS=10
PORT=8080
I2C_BUS=1
I2C_ADDRESS=0x62
DATABASE_PATH=luft-control.sqlite3
LOW_POWER=false
```

### Run

```sh
cargo run --release
```

CLI values override `.env` values:

```sh
cargo run --release -- \
  --port 4444 \
  --poll-interval-seconds 120 \
  --i2c-bus 2 \
  --i2c-address 0x62 \
  --database-path /home/srsatt/luft-control/luft-control.sqlite3
```

Endpoints:

```sh
curl http://localhost:8080/current
curl 'http://localhost:8080/history?from=1782900000&to=1782986400'
```

`/history` streams newline-delimited JSON (`application/x-ndjson`), one stored measurement per line.

### Raspberry Pi build

Build on Raspberry Pi:

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libsqlite3-dev i2c-tools
cargo build --release
sudo ./target/release/luft-control
```

64-bit cross-build from another machine:

```sh
rustup target add aarch64-unknown-linux-gnu
cargo build --release --target aarch64-unknown-linux-gnu
```

32-bit Raspberry Pi OS target:

```sh
rustup target add armv7-unknown-linux-gnueabihf
cargo build --release --target armv7-unknown-linux-gnueabihf
```

Enable I2C on Pi with `sudo raspi-config`, then verify sensor:

```sh
i2cdetect -y 1
```

Expected SCD41 address: `0x62`.

### Tests

```sh
cargo test
```
