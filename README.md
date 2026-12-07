# nups – web monitor for a NUT UPS

Rust backend (Axum, one binary) + Vite/Preact/TypeScript UI. Shows UPS state, mains input, load and
battery live, and runs/evaluates battery self-tests.

```
backend/   Rust: NUT client, poller, SSE stream, test runner, SQLite history, serves web/dist
web/       Vite + Preact + TS (relative paths, works under any URL prefix)
```

## Run

```bash
make build
make run-mock                  # simulated UPS, http://127.0.0.1:8421/
```

Remote NUT host (when `upsd` listens on its loopback only, tunnel to it):

```bash
make tunnel NUT_HOST=nut-host  # terminal 1: localhost:3493 -> remote upsd
make run                       # terminal 2 (or install the service instead)
```

## Install as a service

```bash
make install     # binary -> ~/.local/bin, UI -> ~/.local/share/nups/web,
                 # config.toml (only if missing, 0600) -> ~/.config/nups, units -> ~/.config/systemd/user
$EDITOR ~/.config/nups/config.toml
make enable      # systemctl --user enable --now nups-tunnel nups
loginctl enable-linger $USER   # optional: start at boot without a login
```

`contrib/` holds the sources: `config.example.toml`, `nups.service`, `nups-tunnel.service`
(drop the tunnel and `Wants=` if nups runs on the NUT host itself).

## Configuration

`~/.config/nups/config.toml` (see `contrib/config.example.toml`); precedence is flag > environment
(`NUPS_*`, `NUT_*`) > file > default. Keys: `listen`, `nut_addr`, `ups`, `nut_user`, `nut_password`,
`token`, `min_charge`, `db`, `static_dir`, `mock`. Unknown keys are rejected.

### Self-tests (write access)

Read-only until `nut_user` + `nut_password` (a NUT account with `instcmds` for `test.battery.*`, see
`/etc/nut/upsd.users`) are set in `config.toml`. Starting or aborting a test also needs the bearer token
(typed once into the UI, kept in sessionStorage; `make token` prints it):

1. `token` in `config.toml`, else
2. `~/.config/nups/token.txt`, else
3. generated into `token.txt` on first start.

`config.toml` and `token.txt` are kept at mode 0600 (nups tightens them if they are more open).

Safety: tests only start when the UPS is online, no test runs, and charge >= 80 % (deep: >= 95 %).
Quick test times out after 60 s, deep after 15 min. Dangerous commands (`load.off`, `shutdown.*`)
are never exposed.

### API (relative to the app root)

`GET api/ups` · `GET api/stream` (SSE) · `GET api/history` · `GET api/health` · `GET api/tests` ·
`POST api/test {"command":"test.battery.start.quick"}` · `POST api/test/abort`

## Troubleshooting

`upsc` / the UI hang with "NUT not responding": the `usbhid-ups` driver can wedge after USB errors.
On the NUT host: `sudo systemctl restart nut-driver nut-server nut-monitor`.
