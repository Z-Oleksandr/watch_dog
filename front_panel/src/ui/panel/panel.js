import { DecoGauge } from "../../render/gauge/deco_gauge.js";
import { GaugeCluster } from "../../render/gauge/gauge_cluster.js";
import { percentZones } from "../../render/gauge/drawing.js";
import { log } from "../../util/logger.js";
import { readFlag, writeFlag } from "../../util/storage.js";
import { createBatteryGauge, showBattery } from "./battery_dial.js";
import { driveReading, sameTemps, summarizeDriveTemps } from "./drive_temps.js";
import {
    distributeThreads,
    gpuClusterOptions,
    groupSensors,
    tempClusterOptions,
} from "./layout.js";
import { NetworkGauge } from "./network_dial.js";
import { buildUnavailableSection } from "./unavailable_section.js";

const MOBILE_BREAKPOINT_PX = 768;
const MAX_CPU_CLUSTERS_DESKTOP = 4;
const MAX_CPU_CLUSTERS_MOBILE = 2;
/** Remembered so that a reload lays the row out for the battery before the engine reports it. */
const HAS_BATTERY_KEY = "wd_has_battery";
/** Remembered so that a reload does not add the GPU section a moment after the others. */
const HAS_GPU_KEY = "wd_has_gpu";
/** Remembered so that a reload does not move what stands below the temperature. */
const HAS_TEMP_KEY = "wd_has_temp";
/** Stands for the sensors of the last visit until the engine reports them. */
const REMEMBERED_SENSOR = Object.freeze({ display: "", critical: null });
/** Stands for the GPUs of the last visit until the engine reports them. */
const REMEMBERED_GPU = Object.freeze({ name: null });

const round = (v) => Math.round(v);

/**
 * The gauge dashboard: CPU, temperature and storage clusters plus RAM and
 * network dials, and on machines that have them a GPU cluster and a battery
 * dial. Built once with
 * placeholders, rebuilt from the topology frame, and updated from stats frames.
 */
export class Panel {
    #roots;
    #cpuCluster = null;
    #tempCluster = null;
    #gpuCluster = null;
    #storageCluster = null;
    #ramGauge = null;
    #netGauges = [];
    #batteryGauge = null;
    #tempPlacard = null;
    #cpuDistribution = [];
    #tempGroups = [];
    #netTesting = false;
    #topologyKey = null;
    #diskTempWarnings = [];
    #lastDiskTemps = null;

    /**
     * @param {{ cpu: HTMLElement, temp: HTMLElement, gpu: HTMLElement,
     *           storage: HTMLElement, ram: HTMLElement, netDown: HTMLElement, netUp: HTMLElement,
     *           battery: HTMLElement }} roots
     */
    constructor(roots) {
        this.#roots = roots;
        this.#buildDefault();
    }

    get isInitialized() {
        return this.#topologyKey !== null;
    }

    /**
     * Builds the gauges for a topology frame. Re-applying the same topology is
     * a no-op; a different one (engine restarted with new hardware) rebuilds.
     */
    applyTopology(data) {
        const key = JSON.stringify([
            data.num_cpus,
            data.disks_space,
            data.init_ram_total,
            data.temp_sensors,
            data.disks_temp_warning,
            Boolean(data.has_battery),
            data.gpus ?? [],
        ]);
        if (key === this.#topologyKey) {
            return;
        }
        if (this.#topologyKey !== null) {
            log.info("panel", "topology changed, rebuilding gauges");
        }
        this.#topologyKey = key;
        this.#teardown();

        const numCpus = data.num_cpus;
        const maxClusters =
            window.innerWidth < MOBILE_BREAKPOINT_PX
                ? MAX_CPU_CLUSTERS_MOBILE
                : MAX_CPU_CLUSTERS_DESKTOP;
        const clusterCount = Math.min(maxClusters, numCpus);
        this.#cpuDistribution = distributeThreads(numCpus, clusterCount);

        let threadStart = 0;
        const cpuMembers = this.#cpuDistribution.map((count) => {
            const label =
                count === 1 ? `T${threadStart}` : `T${threadStart}-${threadStart + count - 1}`;
            threadStart += count;
            return { label, unit: "%", max: 100, format: round };
        });

        this.#cpuCluster = new GaugeCluster(this.#roots.cpu, {
            id: "cpu",
            title: "CPU",
            summary: { label: "CPU", unit: "%", max: 100, format: round },
            members: cpuMembers,
        });

        const sensors = data.temp_sensors || [];
        writeFlag(HAS_TEMP_KEY, sensors.length > 0);
        if (sensors.length === 0) {
            this.#tempPlacard = buildUnavailableSection(
                this.#roots.temp,
                "Temperature",
                "sensors not available"
            );
        } else {
            this.#tempGroups = groupSensors(sensors);
            this.#tempCluster = new GaugeCluster(
                this.#roots.temp,
                tempClusterOptions(this.#tempGroups)
            );
        }

        const gpus = data.gpus ?? [];
        writeFlag(HAS_GPU_KEY, gpus.length > 0);
        this.#gpuCluster = this.#buildGpuCluster(gpus);

        const ramMax = Math.round(data.init_ram_total / 1000);
        this.#ramGauge = new DecoGauge(this.#roots.ram, {
            label: "RAM",
            unit: "GB",
            max: ramMax,
            zones: percentZones(ramMax),
            format: round,
        });

        this.#netGauges = this.#buildNetGauges();
        writeFlag(HAS_BATTERY_KEY, Boolean(data.has_battery));
        this.#batteryGauge = this.#buildBatteryGauge(data.has_battery);

        this.#diskTempWarnings = data.disks_temp_warning ?? [];
        const diskMembers = data.disks_space.map((space, i) => ({
            label: `Disk ${i}`,
            unit: "GB",
            max: space,
            zones: percentZones(space),
            format: round,
        }));

        this.#storageCluster = new GaugeCluster(this.#roots.storage, {
            id: "storage",
            title: "Storage",
            summary:
                diskMembers.length === 1
                    ? diskMembers[0]
                    : {
                          label: "Total",
                          unit: "%",
                          max: 100,
                          zones: percentZones(100),
                          aggregate: "sum-ratio",
                          format: round,
                      },
            members: diskMembers,
            stacked: true,
        });
    }

    applyStats(data) {
        if (!this.isInitialized) {
            return;
        }

        const usage = data.cpu_usage;
        let offset = 0;
        const clusterValues = this.#cpuDistribution.map((count) => {
            const slice = usage.slice(offset, offset + count);
            offset += count;
            if (slice.length === 0) return 0;
            return slice.reduce((a, b) => a + b, 0) / slice.length;
        });
        const overall = usage.length ? usage.reduce((a, b) => a + b, 0) / usage.length : 0;
        this.#cpuCluster.setValues(clusterValues, overall);

        if (this.#tempCluster && Array.isArray(data.temperatures)) {
            const groupValues = this.#tempGroups.map((group) => {
                const readings = group.indices
                    .map((i) => data.temperatures[i])
                    .filter((t) => typeof t === "number");
                return readings.length ? Math.max(...readings) : 0;
            });
            this.#tempCluster.setValues(groupValues);
        }

        this.#gpuCluster?.setValues(
            this.#gpuCluster.values.map((_, i) => data.gpu_usage?.[i] ?? null)
        );

        this.#ramGauge.set(data.ram_used / 1000);
        this.#storageCluster.setValues(data.disks_used_space.map((used) => used / 1000));
        this.#applyDiskTemps(data.disks_temperatures);

        [data.network_received, data.network_transmitted].forEach((rate, i) =>
            this.#netGauges[i].showTraffic(rate, {
                intervalMs: data.network_interval_ms,
                isTesting: this.#netTesting,
            })
        );
        if (this.#batteryGauge) {
            showBattery(this.#batteryGauge, data.battery ?? null);
        }
    }

    sweep() {
        this.#clusters().forEach((c) => c.sweep());
        this.#gauges().forEach((g) => g.sweep());
    }

    zero() {
        this.#lastDiskTemps = null;
        this.#clusters().forEach((c) => c.zero());
        this.#ramGauge?.set(0);
        this.#netGauges.forEach((g) => g.reset());
        if (this.#batteryGauge) {
            showBattery(this.#batteryGauge, null);
        }
    }

    setNetTesting(state) {
        this.#netTesting = Boolean(state);
    }

    destroy() {
        this.#teardown();
        this.#topologyKey = null;
    }

    /** Drive temperatures change every 30 s but arrive with every stats frame. */
    #applyDiskTemps(temps) {
        if (!Array.isArray(temps) || sameTemps(temps, this.#lastDiskTemps)) {
            return;
        }
        this.#lastDiskTemps = temps;
        const warnings = this.#diskTempWarnings;
        const readings = temps.map((celsius, i) => driveReading(celsius, warnings[i]));
        const summary = readings.length === 1 ? readings[0] : summarizeDriveTemps(temps, warnings);
        this.#storageCluster.setAuxReadings(readings, summary);
    }

    #clusters() {
        return [this.#cpuCluster, this.#tempCluster, this.#gpuCluster, this.#storageCluster].filter(
            Boolean
        );
    }

    #gauges() {
        return [this.#ramGauge, ...this.#netGauges, this.#batteryGauge].filter(Boolean);
    }

    #buildNetGauges() {
        return [
            new NetworkGauge(this.#roots.netDown, "Down"),
            new NetworkGauge(this.#roots.netUp, "Up"),
        ];
    }

    /** The slot is shown first, so that the dials are drawn at their final size. */
    #buildGpuCluster(gpus) {
        this.#roots.gpu.hidden = gpus.length === 0;
        return gpus.length > 0 ? new GaugeCluster(this.#roots.gpu, gpuClusterOptions(gpus)) : null;
    }

    /** The slot is shown first, so that the dial is drawn at its final size. */
    #buildBatteryGauge(hasBattery) {
        this.#roots.battery.hidden = !hasBattery;
        return hasBattery ? createBatteryGauge(this.#roots.battery) : null;
    }

    #buildDefault() {
        this.#cpuCluster = new GaugeCluster(this.#roots.cpu, {
            id: "cpu",
            title: "CPU",
            summary: { label: "CPU", unit: "%", max: 100, format: round },
            members: [{}],
        });
        if (readFlag(HAS_TEMP_KEY)) {
            this.#tempCluster = new GaugeCluster(
                this.#roots.temp,
                tempClusterOptions([REMEMBERED_SENSOR])
            );
        } else {
            this.#tempPlacard = buildUnavailableSection(
                this.#roots.temp,
                "Temperature",
                "awaiting connection"
            );
        }
        this.#gpuCluster = this.#buildGpuCluster(readFlag(HAS_GPU_KEY) ? [REMEMBERED_GPU] : []);
        this.#ramGauge = new DecoGauge(this.#roots.ram, {
            label: "RAM",
            unit: "%",
            max: 100,
            format: round,
        });
        this.#netGauges = this.#buildNetGauges();
        this.#batteryGauge = this.#buildBatteryGauge(readFlag(HAS_BATTERY_KEY));
        this.#storageCluster = new GaugeCluster(this.#roots.storage, {
            id: "storage",
            title: "Storage",
            summary: { label: "Disk", unit: "%", max: 100, format: round },
            members: [{}],
        });
    }

    #teardown() {
        this.#clusters().forEach((c) => c.destroy());
        this.#gauges().forEach((g) => g.destroy());
        if (this.#tempPlacard) {
            this.#tempPlacard.remove();
        }
        this.#cpuCluster =
            this.#tempCluster =
            this.#gpuCluster =
            this.#storageCluster =
            this.#ramGauge =
            this.#batteryGauge =
            this.#tempPlacard =
                null;
        this.#netGauges = [];
        this.#tempGroups = [];
        this.#cpuDistribution = [];
        this.#diskTempWarnings = [];
        this.#lastDiskTemps = null;
    }
}
