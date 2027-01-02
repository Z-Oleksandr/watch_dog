/**
 * Every constant of the simulated engine. Units follow the wire protocol:
 * RAM and used disk space in MB, disk size in GB, network in KB per tick,
 * temperatures in °C, uptime in seconds.
 */

export const DEMO_SOCKET_URL = "demo://simulated-engine";

export const DEMO_NOTICE = "Demo mode: every reading is simulated in your browser";

export const SOCKET_READY_STATE = Object.freeze({
    CONNECTING: 0,
    OPEN: 1,
    CLOSING: 2,
    CLOSED: 3,
});

export const CLOSE_NORMAL = 1000;

/** Delay before a simulated connection opens, like a handshake on a LAN. */
export const OPEN_DELAY_MS = 120;

/** Delay before a reply to a request arrives. */
export const REPLY_DELAY_MS = 60;

/** Matches the engine's `CLIENT_STREAM_DELAY`, which the boot animation waits for. */
export const STREAM_DELAY_MS = 5000;

export const TICK_MS = 1000;

/** The engine records one point per five stats ticks. */
export const RECORDING_TICKS_PER_POINT = 5;

export const SECONDS_PER_HOUR = 3600;

export const SYSTEM_INFO = Object.freeze({
    system_name: "Ubuntu",
    kernel_version: "6.8.0-48-generic",
    cpu_arch: "x86_64",
    os_version: "24.04",
    host_name: "watchdog-demo",
    docker: "27.3.1",
});

export const UPTIME_RANGE_S = Object.freeze({ min: 3 * 86_400, max: 41 * 86_400 });

export const CPU = Object.freeze({
    cores: 8,
    idle: Object.freeze({ min: 2, max: 14 }),
    burstTarget: Object.freeze({ min: 55, max: 98 }),
    burstChance: 0.06,
    settleChance: 0.12,
    response: 0.35,
    jitter: 3,
});

/** The simulated processes hold almost 21 GB of the baseline. */
export const RAM = Object.freeze({
    totalMb: 64_000,
    baselineMb: 22_000,
    loadMb: 6_500,
    driftMb: 120,
    response: 0.1,
    minFraction: 0.15,
    maxFraction: 0.92,
});

/**
 * `warningC` is the threshold the engine derives for the drive type; `null`
 * means the disk exposes no temperature sensor.
 */
export const DISKS = Object.freeze([
    Object.freeze({ sizeGb: 1000, usedFraction: 0.46, warningC: 70, idleC: 39 }),
    Object.freeze({ sizeGb: 2000, usedFraction: 0.63, warningC: 70, idleC: 33 }),
    Object.freeze({ sizeGb: 4000, usedFraction: 0.71, warningC: 55, idleC: 36 }),
    Object.freeze({ sizeGb: 500, usedFraction: 0.28, warningC: null, idleC: null }),
]);

export const DISK_ACTIVITY = Object.freeze({
    growthMbPerTick: Object.freeze({ min: 0, max: 18 }),
    cleanupChance: 0.004,
    cleanupFraction: 0.01,
    temperatureLoadC: 7,
    temperatureResponse: 0.02,
    temperatureJitter: 0.15,
});

/** `loadC` is how far above idle the sensor sits at 100 % CPU. */
export const TEMP_SENSORS = Object.freeze([
    Object.freeze({ label: "coretemp Package id 0", critical: 100, idleC: 41, loadC: 44 }),
    Object.freeze({ label: "coretemp Core 0", critical: 100, idleC: 39, loadC: 46 }),
    Object.freeze({ label: "coretemp Core 1", critical: 100, idleC: 40, loadC: 45 }),
    Object.freeze({ label: "nvme Composite", critical: 84, idleC: 37, loadC: 18 }),
    Object.freeze({ label: "acpitz temp1", critical: 98, idleC: 34, loadC: 12 }),
    Object.freeze({ label: "iwlwifi_1 temp1", critical: null, idleC: 36, loadC: 6 }),
]);

export const TEMPERATURE_RESPONSE = 0.12;

export const TEMPERATURE_JITTER_C = 0.3;

export const NETWORK = Object.freeze({
    idleDownKb: Object.freeze({ min: 8, max: 260 }),
    idleUpKb: Object.freeze({ min: 4, max: 120 }),
    burstDownKb: Object.freeze({ min: 2500, max: 110_000 }),
    burstUpKb: Object.freeze({ min: 2000, max: 45_000 }),
    burstChance: 0.015,
    /** A download starts this soon, so that a short visit shows a dial changing its range. */
    firstDownloadTicks: Object.freeze({ min: 10, max: 20 }),
    burstTicks: Object.freeze({ min: 4, max: 16 }),
    /** Smallest share of its peak that a burst carries in a tick. */
    burstFloor: 0.6,
});

/** Its load follows what the simulated processes use. */
export const GPU = Object.freeze({
    name: "AMD Radeon RX 7600",
    response: 0.3,
    jitter: 0.25,
});

/** Historical recordings available before the visitor records anything. */
export const SEEDED_RECORDINGS = Object.freeze([
    Object.freeze({ daysAgo: 6, hours: 2 }),
    Object.freeze({ daysAgo: 3, hours: 6 }),
    Object.freeze({ daysAgo: 1, hours: 1 }),
]);

/** Matches the engine's `PROCESS_INTERVAL`. */
export const PROCESS_LIST_INTERVAL_MS = 3000;

/** The warm-up reads before the engine's first list. */
export const FIRST_PROCESS_LIST_DELAY_MS = 1300;

/** Matches the engine's `PROCESS_LIST_ROWS`. */
export const PROCESS_LIST_ROWS = 40;

/** Processes beyond the simulated ones, which would never make it into a list. */
export const IDLE_PROCESSES = 214;

/**
 * Part of the CPU load that the simulated processes cause. The rest belongs to
 * the idle ones, and leaves room for the gauge to fall while a list is shown.
 */
export const PROCESS_CPU_SHARE = 0.8;

/** How the processes change from list to list. `burstCpu` is a weight, like the CPU in `PROCESSES`. */
export const PROCESS_DRIFT = Object.freeze({
    cpuJitter: 0.15,
    gpuJitter: 0.15,
    ramJitter: 0.01,
    burstChance: 0.005,
    burstCpu: Object.freeze({ min: 40, max: 180 }),
});

/**
 * Invented processes as `[name, CPU % of one core, RAM in MB, GPU %]`; most use
 * no GPU and leave it out. CPU and GPU are weights, by which the processes share
 * the present load of the machine. Kernel threads have no memory of their own,
 * which the engine reports as unknown.
 */
export const PROCESSES = Object.freeze([
    ["media-transcoder-worker-with-a-rather-long-name", 212, 1216, 34],
    ["postgres", 46, 2870],
    ["virtual-machine-monitor", 31, 4914],
    ["photo-indexer", 24, 1630, 6],
    ["search-node", 17, 3388, 3],
    ["blog-server", 12, 733],
    ["container-runtime", 9.5, 412],
    ["reverse-proxy", 7.2, 96],
    ["metrics-collector", 6.1, 318],
    ["redis", 4.8, 221],
    ["home-automation", 3.9, 540],
    ["watch-dog-engine", 1.3, 13],
    ["com.example.synchronization.BackgroundHelperService", 1.1, 268],
    ["mail-filter", 0.9, 455],
    ["feed-reader", 0.8, 187],
    ["kworker/0:1-events", 0.7, null],
    ["kworker/u16:3-flush", 0.6, null],
    ["file-share", 0.6, 142],
    ["backup-agent", 0.5, 386],
    ["printer-queue", 0.4, 38],
    ["time-sync", 0.3, 12],
    ["name-resolver", 0.3, 27],
    ["sshd", 0.2, 9],
    ["login-manager", 0.2, 21],
    ["journal-writer", 0.2, 164],
    ["network-manager", 0.1, 44],
    ["device-events", 0.1, 18],
    ["certificate-renewal", 0, 52],
    ["firewall-rules", 0, 61],
    ["update-notifier", 0, 118],
    ["disk-health", 0, 15],
    ["power-manager", 0, 23],
    ["message-bus", 0, 11],
    ["task-scheduler", 0, 7],
    ["terminal-multiplexer", 0, 33],
    ["shell", 0, 8],
    ["text-editor", 0, 205],
    ["language-server", 0, 842],
    ["build-cache", 0, 967],
    ["package-index", 0, 74],
    ["audio-server", 0, 29],
    ["color-profiles", 0, 16],
    ["thumbnailer", 0, 91],
    ["ksoftirqd/0", 0, null],
    ["migration/0", 0, null],
    ["rcu_preempt", 0, null],
]);

export const CONTAINER_TAIL_LINES = 100;

export const CONTAINER_LINE_INTERVAL_MS = Object.freeze({ min: 400, max: 4500 });

export const CONTAINER_NAMES = Object.freeze([
    "reverse-proxy",
    "blog",
    "postgres",
    "redis",
    "nightly-backup",
]);
