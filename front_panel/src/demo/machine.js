import { DATA_TYPE } from "../protocol/messages.js";
import {
    CPU,
    DISK_ACTIVITY,
    DISKS,
    GPU,
    NETWORK,
    PROCESSES,
    RAM,
    SYSTEM_INFO,
    TEMP_SENSORS,
    TEMPERATURE_JITTER_C,
    TEMPERATURE_RESPONSE,
    TICK_MS,
    UPTIME_RANGE_S,
} from "./config.js";
import { clamp } from "./random.js";

const MB_PER_GB = 1000;
const PERCENT = 100;
const DECIMALS = 10;

/** What the simulated processes use of the GPU together. */
const USUAL_GPU_LOAD = PROCESSES.reduce((total, [, , , gpu = 0]) => total + gpu, 0);

const roundTenth = (value) => Math.round(value * DECIMALS) / DECIMALS;
const sum = (values) => values.reduce((total, v) => total + v, 0);
const mean = (values) => sum(values) / values.length;
const approach = (current, target, response) => current + (target - current) * response;

/**
 * A plausible home server whose readings evolve one tick (one second) at a
 * time. Produces frames in the exact shape and key order the engine sends.
 */
export class SimulatedMachine {
    #random;
    #uptime;
    #cpu;
    #cpuTargets;
    #ramUsed;
    #gpuLoad = USUAL_GPU_LOAD;
    #diskUsed;
    #diskTemps;
    #sensorTemps;
    #downBurst = { ticksLeft: 0, peakKb: 0 };
    #upBurst = { ticksLeft: 0, peakKb: 0 };
    #ticksToFirstDownload;

    /** @param {import("./random.js").Random} random */
    constructor(random) {
        this.#random = random;
        this.#uptime = random.int(UPTIME_RANGE_S.min, UPTIME_RANGE_S.max);
        this.#cpuTargets = Array.from({ length: CPU.cores }, () => this.#idleLoad());
        this.#cpu = [...this.#cpuTargets];
        this.#ramUsed = RAM.baselineMb;
        this.#diskUsed = DISKS.map((disk) => disk.sizeGb * MB_PER_GB * disk.usedFraction);
        this.#diskTemps = DISKS.map((disk) => disk.idleC);
        this.#sensorTemps = TEMP_SENSORS.map((sensor) => sensor.idleC);
        const { min, max } = NETWORK.firstDownloadTicks;
        this.#ticksToFirstDownload = random.int(min, max);
    }

    get uptime() {
        return this.#uptime;
    }

    /**
     * What the last stats frame showed, for the processes that cause it.
     * @returns {{ cpu: number, gpu: number }} `cpu` in percent of one core, `gpu` in percent
     */
    get load() {
        return { cpu: sum(this.#cpu), gpu: this.#gpuLoad };
    }

    /** The `data_type` 0 frame. */
    topology() {
        return {
            data_type: DATA_TYPE.TOPOLOGY,
            num_cpus: CPU.cores,
            num_disks: DISKS.length,
            disks_space: DISKS.map((disk) => disk.sizeGb),
            init_ram_total: RAM.totalMb,
            temp_sensors: TEMP_SENSORS.map(({ label, critical }) => ({ label, critical })),
            disks_temp_warning: DISKS.map((disk) => disk.warningC),
            gpus: [{ name: GPU.name }],
            has_process_gpu: true,
        };
    }

    /** The `data_type` 2 frame, with the current uptime. */
    systemInfo() {
        const { system_name, kernel_version, cpu_arch, os_version, host_name, docker } =
            SYSTEM_INFO;
        return {
            data_type: DATA_TYPE.SYSTEM_INFO,
            system_name,
            kernel_version,
            cpu_arch,
            os_version,
            host_name,
            uptime: this.#uptime,
            docker,
        };
    }

    /** Advances the machine by one second and returns the `data_type` 1 frame. */
    tick() {
        this.#uptime += 1;
        this.#advanceCpu();
        const load = mean(this.#cpu) / PERCENT;
        this.#advanceRam(load);
        this.#advanceGpu();
        this.#advanceDisks(load);
        this.#advanceSensors(load);
        this.#ticksToFirstDownload -= 1;
        if (this.#ticksToFirstDownload === 0) {
            this.#startBurst(this.#downBurst, NETWORK.burstDownKb);
        }

        return {
            data_type: DATA_TYPE.STATS,
            cpu_usage: this.#cpu.map(roundTenth),
            ram_total: RAM.totalMb,
            ram_used: Math.round(this.#ramUsed),
            disks_used_space: this.#diskUsed.map(Math.round),
            network_received: this.#trafficKb(
                this.#downBurst,
                NETWORK.burstDownKb,
                NETWORK.idleDownKb
            ),
            network_transmitted: this.#trafficKb(
                this.#upBurst,
                NETWORK.burstUpKb,
                NETWORK.idleUpKb
            ),
            network_interval_ms: TICK_MS,
            uptime: this.#uptime,
            temperatures: this.#sensorTemps.map(roundTenth),
            disks_temperatures: this.#diskTemps.map((t) => (t === null ? null : roundTenth(t))),
            gpu_usage: [roundTenth(this.#gpuLoad)],
        };
    }

    #idleLoad() {
        return this.#random.between(CPU.idle.min, CPU.idle.max);
    }

    #advanceCpu() {
        const random = this.#random;
        this.#cpuTargets = this.#cpuTargets.map((target) => {
            if (random.chance(CPU.burstChance)) {
                return random.between(CPU.burstTarget.min, CPU.burstTarget.max);
            }
            return random.chance(CPU.settleChance) ? this.#idleLoad() : target;
        });
        this.#cpu = this.#cpu.map((current, i) => {
            const next = approach(current, this.#cpuTargets[i], CPU.response);
            return clamp(next + random.between(-CPU.jitter, CPU.jitter), 0, PERCENT);
        });
    }

    #advanceRam(load) {
        const target = RAM.baselineMb + RAM.loadMb * load;
        const drift = this.#random.between(-RAM.driftMb, RAM.driftMb);
        this.#ramUsed = clamp(
            approach(this.#ramUsed, target, RAM.response) + drift,
            RAM.totalMb * RAM.minFraction,
            RAM.totalMb * RAM.maxFraction
        );
    }

    #advanceGpu() {
        const target = USUAL_GPU_LOAD * this.#random.between(1 - GPU.jitter, 1 + GPU.jitter);
        this.#gpuLoad = approach(this.#gpuLoad, target, GPU.response);
    }

    #advanceDisks(load) {
        const random = this.#random;
        const { growthMbPerTick, cleanupChance, cleanupFraction } = DISK_ACTIVITY;
        this.#diskUsed = this.#diskUsed.map((used, i) => {
            const capacity = DISKS[i].sizeGb * MB_PER_GB;
            const shrink = random.chance(cleanupChance) ? capacity * cleanupFraction : 0;
            const grow = random.between(growthMbPerTick.min, growthMbPerTick.max);
            return clamp(used + grow - shrink, 0, capacity);
        });
        this.#diskTemps = this.#diskTemps.map((current, i) => {
            if (current === null) return null;
            const { temperatureLoadC, temperatureResponse, temperatureJitter } = DISK_ACTIVITY;
            const target = DISKS[i].idleC + temperatureLoadC * load;
            const jitter = random.between(-temperatureJitter, temperatureJitter);
            return approach(current, target, temperatureResponse) + jitter;
        });
    }

    #advanceSensors(load) {
        this.#sensorTemps = this.#sensorTemps.map((current, i) => {
            const sensor = TEMP_SENSORS[i];
            const target = sensor.idleC + sensor.loadC * load;
            const jitter = this.#random.between(-TEMPERATURE_JITTER_C, TEMPERATURE_JITTER_C);
            return approach(current, target, TEMPERATURE_RESPONSE) + jitter;
        });
    }

    /** Any size between small and large is as likely as any other. */
    #startBurst(burst, { min, max }) {
        const random = this.#random;
        const size = random.between(0, 1);
        burst.ticksLeft = random.int(NETWORK.burstTicks.min, NETWORK.burstTicks.max);
        burst.peakKb = min * Math.pow(max / min, size);
    }

    /** Traffic of one tick. Now and then a burst starts. */
    #trafficKb(burst, burstKb, idleKb) {
        const random = this.#random;
        if (burst.ticksLeft === 0 && random.chance(NETWORK.burstChance)) {
            this.#startBurst(burst, burstKb);
        }
        if (burst.ticksLeft === 0) {
            return Math.round(random.between(idleKb.min, idleKb.max));
        }
        burst.ticksLeft -= 1;
        return Math.round(burst.peakKb * random.between(NETWORK.burstFloor, 1));
    }
}
