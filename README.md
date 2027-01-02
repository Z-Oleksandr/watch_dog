# Watch Dog

This is a system resources monitoring app, developed primarily for headless servers.
The main idea is to be able to see the state of the server's system using any device connected to the local network.

The panel shows, live in the browser:

- gauges for the CPU, the temperatures, the GPU (on macOS, and with an AMD or NVIDIA card on Linux), the RAM, the network traffic, the storage with the temperature of each drive, and the battery if there is one. Select a heading with a number, for example "Storage", to see each of them;
- the specifications of the machine;
- a list of the heaviest processes, by CPU, GPU or RAM;
- the output of running docker containers;
- recordings of CPU, RAM and network over hours or days, as charts.

## Check out a demo [here](https://theblog.sbmedia.dev/watch_dog/)!

![The dashboard: gauges for CPU, temperature and GPU on the left, RAM and network at the top, storage on the right, and in the middle the specifications, the process list on the teleprinter and the switches and buttons](docs/dashboard.png)

*The dashboard with the process list open. All data in the picture is simulated.*

## How to run:

### Prerequisites:

-   You need to have Node.js 22 or newer and npm installed in order to run the front-end of the app. Building it from source needs Node.js 22.18 or newer.

### Steps (from a release, recommended):

1. Download `watch_dog-vX.Y.Z-full.tar.gz` from the [GitHub Releases](https://github.com/Z-Oleksandr/watch_dog/releases) page.
2. Unpack it: `tar -xzf watch_dog-vX.Y.Z-full.tar.gz`. All binaries in the release are packed inside the archives: the full bundle ships with the front-end already built and prebuilt engine binaries for Linux (x86_64), Windows (x86_64) and macOS (arm64) in `engine/app_linux|app_windows|app_macos`. The standalone `engine-*` archives contain just the engine executable for that platform, for updating an existing installation.
3. Move to front_panel dir `cd watch_dog/front_panel/`
4. Execute `npm ci --omit=dev`
5. Execute `npm run watch_dog` (works on Linux, Windows and macOS; the older `watch_dog_win` / `watch_dog_mac` names still work as aliases)
6. In browser open `http://localhost:9000`

P.S.: for drive temps see [Drive temperatures](#drive-temperatures).

### Steps (from source):

1. Clone the project.
2. Either download the engine archive for your platform from [Releases](https://github.com/Z-Oleksandr/watch_dog/releases) and unpack it into `engine/app_linux/` (or `app_windows/` / `app_macos/`), for example `mkdir -p engine/app_linux && tar -xzf engine-linux-x86_64-vX.Y.Z.tar.gz -C engine/app_linux/`, or build it yourself with `cd engine && cargo build --release` and use `npm run launch` later instead of `npm run watch_dog`. On macOS, if the build reports `'libproc.h' file not found`, run `export SDKROOT="$(xcrun --show-sdk-path)"` first.
3. Move to front_panel dir `cd front_panel/`
4. Execute `npm ci`
5. Execute `npm run build`
6. Execute `npm run watch_dog` (or `npm run launch` to use the engine you built in `engine/target/release`)
7. In browser open `http://localhost:9000`

P.S.: for drive temps see [Drive temperatures](#drive-temperatures).

And that is basically it, **however** that is more of a test run. In order to fulfill the main purpose of the app it has to run in the background on a server (as an example we will take a server running a linux OS) and be accessible at any time from any other device in the local network (it could also be set up to only be accessible from one specific device, but we will save that for later).

1. This step remains the same => download and unpack the release (or clone and build from source).
2. If the server has SATA drives (HDD or SATA SSD), load the `drivetemp` kernel module so their temperatures can be shown, now and on every boot: `sudo modprobe drivetemp && echo drivetemp | sudo tee /etc/modules-load.d/drivetemp.conf`. NVMe drives need nothing. This step needs root; the app itself runs as a normal user. See [Drive temperatures](#drive-temperatures).
3. Choose a process manager, which will allow the app to run in the background, for example pm2 (a process manager for Node.js apps)
4. Execute `npm install -g pm2`
5. Move to front_panel dir `cd watch_dog/front_panel/`
6. Execute `npm ci --omit=dev` (from a release) or `npm ci && npm run build` (from source)
7. Start the app `pm2 start npm --name watch_dog -- run watch_dog` (with an engine you built yourself: `-- run launch` at the end)
8. If you have firewall enabled, allow access at port 9000: `ufw allow 9000`. The browser talks to the engine through the front panel (`/ws`), so port 8999 stays closed; the launcher binds the engine to `127.0.0.1` only.
9. Now you can access the app from any device in your local network at `http://<server-private-ip>:9000`
10. To have pm2 automatically run on system startup execute: `pm2 startup`, run the command it prints, and then `pm2 save`, so that the app is started too

Note: the launcher makes the engine binary executable itself. If that fails (read-only filesystem), run `chmod +x engine/app_linux/engine` from the project root.

Note: the panel has no login. Anyone who can open it also sees the names of the running processes and the output of the docker containers.

### Updating

**From a release:** delete a `watch_dog-old` left from the last update. Then, in the folder that holds `watch_dog`, with the new version instead of `X.Y.Z`:

```
curl -fLO https://github.com/Z-Oleksandr/watch_dog/releases/download/vX.Y.Z/watch_dog-vX.Y.Z-full.tar.gz
```

Stop the app with `Ctrl-C` or `pm2 stop watch_dog`, and replace it:

```
mv watch_dog watch_dog-old
tar -xzf watch_dog-vX.Y.Z-full.tar.gz
cp -R watch_dog-old/logs watch_dog/
cd watch_dog/front_panel
npm ci --omit=dev
```

Leave out the `cp` line if you have no recordings. On macOS use `curl` as shown, since macOS blocks the engine of an archive downloaded with a browser.

**From source:** in `watch_dog` (on Windows, stop the app first):

```
git pull
cd engine
cargo build --release
cd ../front_panel
npm ci
npm run build
```

With a downloaded engine, unpack the new one as in step 2 of [the steps from source](#steps-from-source) instead of running `cargo build --release`. If `git pull` refuses because of `package-lock.json`, run `git checkout front_panel/package-lock.json` first.

Then stop the app if it still runs (`Ctrl-C`) and start it again in `front_panel/` with the command you used before, or run `pm2 restart watch_dog`. Reload the page in the browser. If the app finds at the start that a part is still out of date, it prints which one and what to run (under pm2 see `pm2 logs watch_dog`).

### Front panel configuration (optional)

`npm run watch_dog` / `npm run launch` start two processes: the Node host (`front_panel/server`) that serves the page and proxies the WebSocket, and the engine. Both read optional environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `FRONT_PANEL_PORT` | `9000` | Port the page is served on. `0` picks any free port and logs it. |
| `FRONT_PANEL_BIND` | `0.0.0.0` | Address the page is served on. Use `127.0.0.1` for a single-machine setup. |
| `ENGINE_ADDR` | `127.0.0.1:8999` | Where the host forwards `/ws` to. Must match the engine's `WATCH_DOG_ADDR`. |
| `FRONT_PANEL_LOG` | `info` | Host log verbosity: `off`, `error`, `warn`, `info` or `debug`. |

`GET /health` on the front panel port returns `{"status":"ok"}` for process managers and reverse proxies. If you put the panel behind HTTPS, the page connects with `wss://` automatically; see [Reverse proxies and other origins](#reverse-proxies-and-other-origins).

### Engine configuration (optional)

The engine reads four environment variables, all optional:

| Variable | Default | Purpose |
| --- | --- | --- |
| `WATCH_DOG_ADDR` | `0.0.0.0:8999` | Address the engine binds to. When started through the npm scripts it defaults to `127.0.0.1:8999`, since browsers reach it through the front panel's proxy. |
| `WATCH_DOG_LOG` | `info` | Log verbosity: `off`, `error`, `warn`, `info`, `debug` or `trace`. `RUST_LOG` is honoured too. |
| `WATCH_DOG_ALLOWED_ORIGINS` | none | Extra web origins that may connect, separated by commas, for example `https://panel.example.com`. Only needed in the cases [below](#reverse-proxies-and-other-origins). |
| `WATCH_DOG_NVIDIA` | `on` | `off` makes the engine leave NVIDIA GPUs alone. Linux only. |

The engine stops cleanly on `SIGINT` and `SIGTERM`, closing open browser connections with a proper close frame first, so `pm2 restart watch_dog` and `pm2 stop watch_dog` are safe.

Note: the set of disks, temperature sensors, network interfaces, GPUs and batteries is detected once when the engine starts. If you attach a new drive, restart the engine to have it appear on the panel.

### Reverse proxies and other origins

The engine accepts a browser only if the page comes from the panel itself. Without a reverse proxy there is nothing to configure. A reverse proxy has to forward WebSocket connections and pass the `Host` header on unchanged:

- nginx: `proxy_set_header Host $http_host;`
- Apache: `ProxyPreserveHost On`

If the proxy cannot do that, or if the page is served from somewhere else than the panel, list the origin as the browser shows it, with scheme and port and without a path: `WATCH_DOG_ALLOWED_ORIGINS=https://panel.example.com`. Under pm2, a changed variable takes effect with `pm2 restart watch_dog --update-env`.

If your own page is refused, the teleprinter keeps printing `Reconnecting in ...` and the engine log has a line `Refused a browser connection from ...` with the origin and the host it compared.

### Drive temperatures

Each storage gauge shows its drive's temperature above the needle hub, refreshed every 30 seconds. When there are several disks, the summary gauge shows the average, or the hottest drive that is over its limit. The number turns red at a threshold that depends on the drive type:

| Drive | Red from |
| --- | --- |
| Spinning disk (HDD) | 55 °C |
| NVMe / SSD reporting its own limit | That limit (NVMe WCTEMP) minus 5 °C |
| SSD without a reported limit | 70 °C |

A disk on LVM, LUKS or software RAID shows the hottest drive beneath it, against the strictest threshold among them.

- Linux: temperatures are read from the kernel's hwmon sensors. The engine needs no root for this.
- macOS (Apple silicon): the internal SSD's temperature (the `NAND` sensor, also shown in the Temperature section as "SSD") is shown on the system disk. External drives show no temperature.
- Windows: not supported yet.
- NVMe drives work out of the box on kernel 5.5 or newer.
- SATA drives need the `drivetemp` kernel module (setup step 2 above). The engine logs a hint at startup for every SATA drive without a sensor. After loading the module, restart the engine (`pm2 restart watch_dog`), since sensors are detected once at startup.

  To activate:
  `sudo modprobe drivetemp && echo drivetemp | sudo tee /etc/modules-load.d/drivetemp.conf`

  To undo:
  `sudo rm /etc/modules-load.d/drivetemp.conf && sudo modprobe -r drivetemp`

- Reading a SATA drive's temperature sends it a SMART command, which on some HDDs resets the spin-down timer. Drives are only read while a panel is open or a recording runs, so disks can still spin down when nobody is watching.
- ZFS datasets and network shares have no single drive behind them and show no temperature.

Temperature section gauges turn their reading red at 90 °C, or earlier for a sensor whose critical value is low (at 85 % of it, where its red zone starts). The summary turns red whenever any sensor does.

### Other gauges

- Network: "Down" and "Up" show the current transfer rate in megabits per second (Mb/s). The range of each dial follows the traffic.
- GPU: the gauge below the temperature shows how busy the GPU is. It appears on macOS and on Linux with an AMD GPU (`amdgpu` driver) or an NVIDIA GPU (NVIDIA's own driver); with several GPUs it shows the busiest one.
- Battery: on a machine with an internal battery, a fourth gauge in the top row shows its charge. A glowing `AC` above the needle hub means that the charger is connected, and a `+` after the charge that the battery is charging.

## Instruction manual:

### Start logging process

-   In order to start the process of logging system stats (cpu, ram and network) you need to follow these steps:

1. Flip the `functions` toggle switch
2. Press the `logging` button
3. Using `+` and `-` buttons select the duration of the log recording (in hours)
4. Press `start` button (to cancel flip the `functions` toggle switch)

That's it - the process of recording logs has started.

### Display charts for a log

-   You can choose a previously created log file and display the data as a diagram.

1. Press `get chart` button (it is there while `functions` and `ext buttons` are off)
2. Using `+` and `-` buttons select the number of the log, which you want to display
3. Press `accept` button
4. Press `show chart` button

That's it - a visual representation of the chosen log will be displayed.

### Display latest log on a chart

-   You can use a shortcut and directly display the latest available log. If a logging process is in progress - the state at the moment of request, of the log, which is being created, will be displayed. The logging process will continue nonetheless. A new log appears about a minute after its start.

1. Flip the `ext buttons` toggle switch
2. Press `latest log` button

That's it - a visual representation of the latest log will be displayed.

### Show the heaviest processes

-   You can see what is using the CPU, the RAM and the GPU right now, as a list that refreshes every 3 seconds.

1. Flip the `functions` toggle switch
2. Press the `processes` button
3. Press `by CPU` or `by RAM` to choose the order. On a machine with a GPU gauge the buttons offer the two orders not in use: `sort by CPU`, `sort by GPU` or `sort by RAM`
4. Press `stop list` (or flip the `functions` toggle switch) to close the list

The list holds the 40 heaviest processes and can be scrolled with the mouse wheel, by touch or with the arrow keys.

- `CPU %`: 100 % is one core, so a program that uses several cores shows more than 100.
- `GPU %`: 100 % is one GPU.
- `–` means that the value is not known.
- `218 hidden` in the header means that the engine may not read 218 processes, for example those of other users on macOS. They are ranked last, so the heaviest one may be missing from the list.

### Follow the output of a container

-   You can follow the output of running docker containers, each in a window of its own.

1. Flip the `functions` toggle switch
2. Press the `docker log` button
3. Using `+` and `-` buttons select the number of the container
4. Press `select` button (to cancel flip the `functions` toggle switch)

The window opens with the first line of output. Drag it by its title and resize it at the right or bottom edge. `_` minimizes it, `X` closes it. It follows new lines while it is scrolled to the end, and keeps the last 500. After a lost connection or a restart of the container, select the container again.

On Linux the user that runs the engine must be in the `docker` group: `sudo usermod -aG docker $USER`. This gives the user the same power as root. Log in again and restart the engine afterwards (under pm2: `pm2 kill`, which stops all apps that pm2 runs, then start them again). If `DOCKER` in the specifications shows `false`, the engine could not reach docker when it started: check the group and that docker is running, then restart the engine.

### Scrolling

-   Display2 can be scrolled using mouse wheel or by touch. Additionaly under `ext buttons` scrolling with buttons can be enabled.

### Other controls

- `clear D2` empties Display2 (the teleprinter). This button and the next are there, like `get chart`, while `functions` and `ext buttons` are off.
- `reset WS` closes the connection to the engine and opens a new one.
- `net_g test` moves the needles of both network gauges, to check them. Flip it back to see the real traffic.

## Development

From `front_panel/`:

- `npm run dev` serves the page with automatic restarts of the host (run the engine separately with `cargo run` in `engine/`, or use `npm run launch`).
- `npm run build:dev` rebuilds the bundle on every change; `npm run build` produces the production bundle in `dist/`.
- `npm run check` runs ESLint, Prettier and the Vitest suite; CI runs the same plus the builds and the dependency audits. [RELEASING.md](RELEASING.md#ci) lists every check with its local command.
- Development builds accept `?ws=ws://host:8999` to connect straight to a remote engine, and `?mock_temps=1|none` / `?mock_disks=N` to fake sensors (mocked disks include drive temperatures). Neither exists in production builds. What `?ws=` needs to work is in `front_panel/code_rules.md`.
- Coding rules live in `engine/code_rules.md` and `front_panel/code_rules.md`.

## Website demo

`npm run build:demo` (from `front_panel/`) builds a self-contained demo of the panel into `front_panel/dist_demo/`. The engine is simulated in the visitor's browser: the panel talks to an in-page stand-in that speaks the exact engine protocol, so every gauge except the battery, the specifications plaque, recordings and charts, logging, the process list and Docker log portals all work without a server process, WebSocket or host access. Each visitor gets their own simulated machine.

```
npm ci
npm run build:demo -- --env publicPath=/watch_dog/ --env returnUrl=/
```

| Option       | Default | Meaning                                                                 |
| ------------ | ------- | ----------------------------------------------------------------------- |
| `publicPath` | `/`     | URL path the demo is served from; must start and end with `/`.          |
| `returnUrl`  | `/`     | Target of the ribbon's "Return" link; a site path or an `https://` URL. |

Hosting: serve `dist_demo/` as static files at `publicPath` (a request without the trailing slash should redirect to it). The page needs no inline scripts or styles and makes no network requests besides its own files, so it runs under the same strict policy as the real panel (`default-src 'self'`, see `front_panel/server/app.js`). Hashed `*.js` files can be cached as immutable; `index.html` should be `no-cache`.

The simulation is compiled only into this build. `npm run build` never contains it, and CI fails if it does.

The `demo_app` branch is what the website's submodule tracks. Promote a new version of `main` to the website by merging `main` into `demo_app` through a pull request, then updating the submodule pointer in the website repository.
