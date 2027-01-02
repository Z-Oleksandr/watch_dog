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
3. Move to front_panel dir `cd front_panel/`
4. Execute `npm ci --omit=dev`
5. Execute `npm run watch_dog` (works on Linux, Windows and macOS; the older `watch_dog_win` / `watch_dog_mac` names still work as aliases)
6. In browser open `http://localhost:9000`

P.S.: for drive temps see [Drive temperatures](#drive-temperatures).

### Steps (from source):

1. Clone the project.
2. Either download the engine archive for your platform from [Releases](https://github.com/Z-Oleksandr/watch_dog/releases) and unpack it into `engine/app_linux/` (or `app_windows/` / `app_macos/`), for example `tar -xzf engine-linux-x86_64-vX.Y.Z.tar.gz -C engine/app_linux/`, or build it yourself with `cd engine && cargo build --release` and use `npm run launch` later instead of `npm run watch_dog`. On macOS, if the build reports `'libproc.h' file not found`, run `export SDKROOT="$(xcrun --show-sdk-path)"` first.
3. Move to front_panel dir `cd front_panel/`
4. Execute `npm ci`
5. Execute `npm run build`
6. Execute `npm run watch_dog` (or `npm run launch` to use the engine you built in `engine/target/release`)
7. In browser open `http://localhost:9000`

P.S.: for drive temps see [Drive temperatures](#drive-temperatures).

And that is basically it, **however** that is more of a test run. In order to fulfill the main purpose of the app it has to run in the background on a server (as an example we will take a server running a linux OS) and be accessible at any time from any other device in the local network (it could also be set up to only be accessible from one specific device, but we will save that for later).

1. This step remains the same => download and unpack the release (or clone and build from source).
2. If the server has SATA drives (HDD or SATA SSD), load the `drivetemp` kernel module so their temperatures can be shown, now and on every boot: `sudo modprobe drivetemp && echo drivetemp | sudo tee /etc/modules-load.d/drivetemp.conf`. NVMe drives need nothing. This is the only step that needs root; the app itself runs as a normal user. See [Drive temperatures](#drive-temperatures).
3. Choose a process manager, which will allow the app to run in the background, for example pm2 (a process manager for Node.js apps)
4. Execute `npm install -g pm2`
5. Move to front_panel dir `cd front_panel/`
6. Execute `npm ci --omit=dev` (from a release) or `npm ci && npm run build` (from source)
7. Start the app `pm2 start npm --name watch_dog -- run watch_dog`
8. If you have firewall enabled, allow access at port 9000: `ufw allow 9000`. The browser talks to the engine through the front panel (`/ws`), so port 8999 stays closed; the launcher binds the engine to `127.0.0.1` only.
9. Now you can access the app from any device in your local network at `http://<server-private-ip>:9000`
10. To have pm2 automatically run on system startup execute: `pm2 startup`

Note: the launcher makes the engine binary executable itself. If that fails (read-only filesystem), run `chmod +x engine/app_linux/engine` from the project root.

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

Note: the set of disks, temperature sensors, network interfaces, GPUs and batteries is detected once when the engine starts. If you attach a new drive, network adapter or GPU, restart the engine to have it appear on the panel.

### Reverse proxies and other origins

Any website can ask a browser to connect to an address in your network. The engine therefore accepts a browser connection only from watch_dog's own page: the host and port in the browser's address bar must be the ones the request was sent to. This works without configuration for `localhost`, IP addresses, `name.local`, your own domain name, mapped ports and SSH tunnels. Programs that are not browsers normally send no `Origin` header and are accepted as well.

A reverse proxy in front of the panel must pass the `Host` header on unchanged:

- **nginx** replaces it by default, also in the WebSocket example of its documentation. Add `proxy_set_header Host $http_host;` to the location. `$host` leaves out the port, so it only works on ports 80 and 443.
- **Apache** replaces it by default. Set `ProxyPreserveHost On`.

If the proxy cannot do that, or if the page is served from somewhere else than the panel, list the origin exactly as the browser shows it, with scheme and port and without a path: `WATCH_DOG_ALLOWED_ORIGINS=https://panel.example.com`. Under pm2, a changed variable takes effect with `pm2 restart watch_dog --update-env`.

If your own page is refused, the panel stays closed, the teleprinter keeps printing `Reconnecting in ...`, and the browser console reports a failed WebSocket connection (Chrome names the code, 403). The engine log then has a line `Refused a browser connection from ...` with the origin and the host it compared. It is written at most once a minute.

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
- SATA drives need the `drivetemp` kernel module (setup step 2 above). To undo that step: `sudo rm /etc/modules-load.d/drivetemp.conf && sudo modprobe -r drivetemp`. The engine logs a hint at startup for every SATA drive without a sensor. After loading the module, restart the engine (`pm2 restart watch_dog`), since sensors are detected once at startup.
- Reading a SATA drive's temperature sends it a SMART command, which on some HDDs resets the spin-down timer. Drives are only read while a panel is open, so disks can still spin down when nobody is watching.
- ZFS datasets and network shares have no single drive behind them and show no temperature.

Temperature section gauges turn their reading red at 90 °C, or earlier for a sensor whose critical value is low (at 85 % of it, where its red zone starts). The summary turns red whenever any sensor does.

### Network gauges

"Down" and "Up" show the current transfer rate in megabits per second (Mb/s), the unit internet plans and network links are rated in. Each dial follows its own traffic and ends at 10, 100, 1000 or 10,000 Mb/s. It widens as soon as a rate passes the end by more than a tenth (for 10,000 Mb/s, twice in a row), and narrows once 30 seconds of traffic have fitted a smaller range. Just past the end the needle rests there, while the digits show the actual rate.

Only hardware interfaces are counted, because traffic through a bridge, bond, VLAN or VPN also passes a network card and would count twice:

- Linux: interfaces that belong to a device, usually `eth*`, `en*` and `wl*`.
- macOS: the `en*` interfaces (Ethernet, Wi-Fi and tethering).
- If there is none, for example inside a container, every interface except loopback is counted.
- Windows: every interface is counted, so VPN and virtual switch traffic can show up twice.

Loopback traffic is never counted. On Linux and macOS with a hardware interface, traffic between containers on the same machine, AirDrop (`awdl0`) and dial-up links (`ppp0`) are not counted either.

Recordings contain the same totals, so a recording made by an older version can show higher rates, as those included loopback and virtual interfaces.

### Docker log windows

A window follows the output of a running container; [the manual](#follow-the-output-of-a-container) says how to open one. Drag it by its title, and resize it at the right edge, the bottom edge or the lower right corner; with the corner focused, the arrow keys do the same. `_` minimizes it to the bottom of the screen. A window stays in place while the page scrolls, and always inside the browser window.

It follows new lines only while it is scrolled to the end, so scroll up to read in peace. It keeps the last 500 lines. Selecting a container that already has a window brings that window to the front. After a lost connection or a restart of the container, select it again to go on. The engine sends the last 100 lines then, so if more were written meanwhile, the older ones are missing.

On Linux the user that runs the engine must be in the `docker` group. That gives the user the same power as root, so it is your choice; everything else works without it. Docker is looked for once, when the engine starts: if `DOCKER` in the specifications shows `false` although it is running, check the group and restart the engine. A new group counts only after the user has logged in again, and under pm2 only after `pm2 kill` and a new start of the app.

### Battery gauge

On a machine with an internal battery, a fourth gauge in the top row shows its charge, refreshed every 10 seconds. Two batteries are shown as one, weighted by capacity. A small, glowing `AC` above the needle hub means that the charger is connected, and a `+` after the charge (`64 % +`) that the battery is charging. The number turns red at 20 % and below while the charger is not connected, and reads `--` while the battery cannot be read. A battery that does not answer within 5 seconds when the engine starts is not shown; restart the engine to look again. Batteries of mice, keyboards and other accessories are not shown. On Windows, a UPS connected by USB can be taken for a battery.

On Linux, some batteries report neither charging nor discharging when a charge limit holds them ("Unknown"). The panel then shows `AC`, even if the charger is not connected.

### GPU gauge

The gauge below the temperature shows how busy the GPU is, refreshed every second. It appears on macOS and on Linux with an AMD GPU (`amdgpu` driver) or an NVIDIA GPU (NVIDIA's own driver); with any other GPU, and on Windows, the panel has no GPU gauge. With several GPUs the gauge shows the busiest one; select the heading to see each of them. The number reads `--` while a GPU cannot be read.

- macOS: the gauge shows the larger of the two values the system offers. Light work in short bursts reads high, by 20 points or more in our measurements. While another monitor or a second engine reads the GPU too, the gauge can jump or read up to about 20 points too low or, with long jobs, too high.
- Linux with AMD: **support for AMD GPUs was written from the documentation of the driver and tested with simulated files only. It has never run on a real card.** Reports are welcome. The engine does not wake a sleeping GPU to read it and shows 0 % for it. An idle GPU that may go to sleep is read only about every 7 seconds, so new work can show up that much later. The gauge covers graphics and computing, not the encoding and decoding of video.
- Linux with NVIDIA: **support for NVIDIA GPUs was written from NVIDIA's documentation and tested with imitations of its library only. It has never run on a real card.** Reports are welcome. While somebody looks at the panel or a recording runs, a process named `watch-dog-gpu` reads the GPU through the library that comes with the driver, and a second one does while the process list is open. They end about 5 seconds after the last look, or within a minute if the driver does not answer. The library is looked for in the folders of the system and in those named in `LD_LIBRARY_PATH`, which some systems such as NixOS need.
  - A GPU that may go to sleep, as in many laptops, is left out, because reading it would keep it awake. The engine's log names it. The setting is `/sys/bus/pci/devices/<address>/power/control`: with `on` the GPU never sleeps and is shown after a restart of the engine. The process list does not count what programs do on a GPU that is left out.
  - On a machine without a screen the driver may start the GPU for every look, which takes a few seconds and shows `--` meanwhile. NVIDIA's persistence daemon (`nvidia-persistenced`) avoids that.
  - A GPU divided into several (MIG) shows `--`, since the driver does not tell its load. The gauge does not cover the encoding and decoding of video.
  - In a container the GPU has to be passed in with NVIDIA's container toolkit.

What single programs use is in the [list of processes](#show-the-heaviest-processes).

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

1. Press `get chart` button
2. Using `+` and `-` buttons select the number of the log, which you want to display (`-` at the first one offers to cancel)
3. Press `accept` button
4. Press `show chart` button

That's it - a visual representation of the chosen log will be displayed.

### Display latest log on a chart

-   You can use a shortcut and directly display the latest available log. If a logging process is in progress, the log which is being created is displayed up to the last full minute. It appears about a minute after the start. The logging process will continue nonetheless.

1. Flip the `ext buttons` toggle switch
2. Press `latest log` button

That's it - a visual representation of the latest log will be displayed.

### Show the heaviest processes

-   You can see what is using the CPU, the RAM and the GPU right now, as a list that refreshes every 3 seconds.

1. Flip the `functions` toggle switch
2. Press the `processes` button
3. Press `by CPU` or `by RAM` to choose the order. Pressing the active one returns to the top of the list. On a machine with a GPU gauge there are three orders, and the buttons offer the two not in use: `sort by CPU`, `sort by GPU`, `sort by RAM`
4. Press `stop list` (or flip the `functions` toggle switch) to get the earlier text back

The list holds the 40 heaviest processes and can be scrolled with the mouse wheel, by touch or with the arrow keys. The number in the header counts all processes, and `218 hidden` means that the engine may not read 218 of them. They come last whatever they use, so one of them can be the heaviest. On macOS these are the processes of other users, unless the engine runs as root. On Windows they are protected processes, unless it runs as administrator, and only the order by CPU is affected. In the order by GPU nothing is hidden on macOS; on Linux with an AMD GPU the processes of other users are, unless the engine runs as root with the right to inspect them (`CAP_SYS_PTRACE`, which containers do not have by default).

- `CPU %`: 100 % is one core, as in `top` and Activity Monitor, so a program that uses several cores shows more than 100. The CPU gauge is different: there 100 % is the whole machine.
- `GPU %`: 100 % is one GPU, as on the gauge. The column is only there on a machine with a GPU gauge. On macOS it can show less than the gauge, for two reasons. While several programs use the GPU at once, macOS counts the time in which their work overlaps for only one of them. So one program can show too little and another too much, and the first in the list is not always the cause of the load. And the work of a program that sets up a new queue on the GPU for every job is partly lost, or even reads 0.0. With an AMD GPU it includes the encoding and decoding of video, so it can show more than the gauge. The time a job waits behind another one counts too, so a program can show up to twice its use or more while others keep the GPU busy. `–` stands there for programs that compute with ROCm, for any program in the first moment after it started to use the GPU, and before kernel 5.19 for all programs that use it, since the driver does not tell their share.
  With an NVIDIA GPU the number is what the driver tells for the last 3 seconds, and the encoding and decoding of video counts there too. The driver looks several times per second and credits only one program each time, so the numbers jump while several programs share the GPU. Programs that draw show `–` until the driver has told the use of one of them, since some drivers never do. The whole column shows `–` with a divided GPU (MIG), and it is not there when the engine runs in a container with process numbers of its own, which is the default.
- `RAM MB`: resident memory on Linux, the working set on Windows, and the memory footprint on macOS, which is the value Activity Monitor shows. One MB is 1,000,000 bytes here, as on the RAM gauge. Activity Monitor and `top` count 1,048,576, so their numbers are about 5 % lower.
- `–` means that the value is not known. A process that has just started shows its CPU after a few seconds, and Linux kernel threads have no memory of their own.
- On a phone the running time and the PID are left out.

The engine reads the processes only while somebody has the list open. Anyone who can open the panel can see the names of the running processes. Command lines, paths and user names are never sent.

### Follow the output of a container

1. Flip the `functions` toggle switch
2. Press the `docker log` button
3. Using `+` and `-` buttons select the number of the container
4. Press `select` button (to cancel flip the `functions` toggle switch)

A window with the output opens. What it can do is described under [Docker log windows](#docker-log-windows).

### Scrolling

-   The teleprinter can be scrolled using mouse wheel or by touch. Additionally, the `ext buttons` toggle switch turns two buttons into `scroll up` and `scroll down`.

### Other controls

While `functions` and `ext buttons` are off, the buttons are `get chart`, `clear D2` and `reset WS`.

- `clear D2` empties the teleprinter.
- `reset WS` closes the connection to the engine and opens a new one.
- `net_g test` moves the needles of both network gauges, to check them. Flip it back to see the real traffic.

## Development

From `front_panel/`:

- `npm run dev` serves the page with automatic restarts of the host (run the engine separately with `npm run launch:none` plus `cargo run` in `engine/`, or use `npm run launch`).
- `npm run build:dev` rebuilds the bundle on every change; `npm run build` produces the production bundle in `dist/`.
- `npm run check` runs ESLint, Prettier and the Vitest suite; CI runs the same plus the builds and the dependency audits. [RELEASING.md](RELEASING.md#ci) lists every check with its local command.
- Development builds accept `?mock_temps=1|none` / `?mock_disks=N` to fake sensors (mocked disks include drive temperatures), and `?ws=ws://host:8999` to connect straight to a remote engine. The front panel host's Content Security Policy blocks such a connection, so `?ws=` only works when another web server serves the page, and the engine must list that server's origin in `WATCH_DOG_ALLOWED_ORIGINS`. None of these exist in production builds.
- Coding rules live in `engine/code_rules.md` and `front_panel/code_rules.md`.

## Website demo

`npm run build:demo` (from `front_panel/`) builds a self-contained demo of the panel into `front_panel/dist_demo/`. The engine is simulated in the visitor's browser: the panel talks to an in-page stand-in that speaks the exact engine protocol, so every gauge, the specifications plaque, recordings and charts, logging, the process list and Docker log portals all work without a server process, WebSocket or host access. Each visitor gets their own simulated machine. It is a server without a battery, so the battery gauge is not part of the demo.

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
