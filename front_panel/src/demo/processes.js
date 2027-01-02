import { DATA_TYPE, PROCESS_ORDER, PROCESS_ORDER_MESSAGE } from "../protocol/messages.js";
import {
    FIRST_PROCESS_LIST_DELAY_MS,
    IDLE_PROCESSES,
    PROCESS_CPU_SHARE,
    PROCESS_DRIFT,
    PROCESS_LIST_INTERVAL_MS,
    PROCESS_LIST_ROWS,
    PROCESSES,
} from "./config.js";

const FIRST_PID = 400;
const MAX_PID_STEP = 900;

/** @returns {string | undefined} the order a request asks for, if there is one */
function decodeOrder(message) {
    return Object.values(PROCESS_ORDER).find((order) => PROCESS_ORDER_MESSAGE[order] === message);
}

/** Heaviest first, unknown values last, ties by PID, as the engine ranks them. */
function heaviest(processes, order) {
    const weight = (process) => process[order] ?? -1;
    return [...processes]
        .sort((a, b) => weight(b) - weight(a) || a.pid - b.pid)
        .slice(0, PROCESS_LIST_ROWS);
}

/** Splits `total` by weight, in tenths as the engine sends them. */
function shareOut(total, weights) {
    const perWeight = total / weights.reduce((sum, weight) => sum + weight, 0);
    return weights.map((weight) => Math.round(weight * perWeight * 10) / 10);
}

/**
 * The process list of one connection. Like the engine, it takes a moment for
 * the first list, sends one every few seconds until stopped, and answers a
 * change of order at once. Its processes share the load of the machine, so that
 * the list never claims much more than the gauges show, and each of them started
 * while the machine was up.
 */
export class ProcessListStream {
    #random;
    #readLoad;
    #readUptime;
    #emit;
    #processes;
    #order = null;
    #hasSent = false;
    #timer = null;

    /**
     * @param {object} options
     * @param {import("./random.js").Random} options.random
     * @param {() => { cpu: number, gpu: number }} options.readLoad  Load of the machine.
     * @param {() => number} options.readUptime  Uptime of the machine in seconds.
     * @param {(frame: object) => void} options.emit
     */
    constructor({ random, readLoad, readUptime, emit }) {
        this.#random = random;
        this.#readLoad = readLoad;
        this.#readUptime = readUptime;
        this.#emit = emit;
        const uptime = readUptime();
        let pid = FIRST_PID;
        this.#processes = PROCESSES.map(([name, usualCpu, usualRam, usualGpu = 0]) => {
            pid += random.int(1, MAX_PID_STEP);
            const startedAt = random.int(0, uptime);
            return {
                pid,
                name,
                usualCpu,
                usualRam,
                usualGpu,
                cpu: usualCpu,
                ram: usualRam,
                gpu: usualGpu,
                startedAt,
                run_time: uptime - startedAt,
            };
        });
    }

    /**
     * @param {number} message
     * @returns {boolean} false when the request names no known order.
     */
    start(message) {
        const order = decodeOrder(message);
        if (order === undefined) return false;
        if (order === this.#order) return true;
        const isRunning = this.#order !== null;
        this.#order = order;
        if (!isRunning) {
            this.#schedule(FIRST_PROCESS_LIST_DELAY_MS);
        } else if (this.#hasSent) {
            this.#send();
        }
        return true;
    }

    stop() {
        clearTimeout(this.#timer);
        this.#order = null;
        this.#hasSent = false;
    }

    #schedule(delayMs) {
        this.#timer = setTimeout(() => {
            this.#advance();
            this.#send();
            this.#schedule(PROCESS_LIST_INTERVAL_MS);
        }, delayMs);
    }

    #advance() {
        const load = this.#readLoad();
        const uptime = this.#readUptime();
        const cpu = shareOut(
            load.cpu * PROCESS_CPU_SHARE,
            this.#processes.map(({ usualCpu }) => this.#cpuWeight(usualCpu))
        );
        const gpu = shareOut(
            load.gpu,
            this.#processes.map(({ usualGpu }) => this.#gpuWeight(usualGpu))
        );
        this.#processes.forEach((process, i) => {
            process.cpu = cpu[i];
            process.gpu = gpu[i];
            process.ram = this.#nextRam(process.usualRam);
            process.run_time = uptime - process.startedAt;
        });
    }

    #cpuWeight(usual) {
        if (usual === 0) return 0;
        const { burstChance, burstCpu, cpuJitter } = PROCESS_DRIFT;
        return this.#random.chance(burstChance)
            ? this.#random.between(burstCpu.min, burstCpu.max)
            : usual * this.#random.between(1 - cpuJitter, 1 + cpuJitter);
    }

    #nextRam(usual) {
        if (usual === null) return null;
        const { ramJitter } = PROCESS_DRIFT;
        return Math.round(usual * this.#random.between(1 - ramJitter, 1 + ramJitter));
    }

    #gpuWeight(usual) {
        const { gpuJitter } = PROCESS_DRIFT;
        return usual * this.#random.between(1 - gpuJitter, 1 + gpuJitter);
    }

    #send() {
        this.#hasSent = true;
        this.#emit({
            data_type: DATA_TYPE.PROCESS_LIST,
            order: this.#order,
            total: this.#processes.length + IDLE_PROCESSES,
            unreadable: 0,
            processes: heaviest(this.#processes, this.#order).map(
                ({ pid, name, cpu, ram, gpu, run_time }) => ({
                    pid,
                    name,
                    cpu,
                    ram,
                    gpu,
                    run_time,
                })
            ),
        });
    }
}
