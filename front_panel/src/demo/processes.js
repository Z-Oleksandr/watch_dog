import { DATA_TYPE, PROCESS_ORDER, PROCESS_ORDER_MESSAGE } from "../protocol/messages.js";
import {
    FIRST_PROCESS_LIST_DELAY_MS,
    IDLE_PROCESSES,
    PROCESS_DRIFT,
    PROCESS_LIST_INTERVAL_MS,
    PROCESS_LIST_ROWS,
    PROCESSES,
    SECONDS_PER_HOUR,
} from "./config.js";

const FIRST_PID = 400;
const MAX_PID_STEP = 900;
const MAX_RUN_TIME_S = 40 * 24 * SECONDS_PER_HOUR;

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

/**
 * The process list of one connection. Like the engine, it takes a moment for
 * the first list, sends one every few seconds until stopped, and answers a
 * change of order at once.
 */
export class ProcessListStream {
    #random;
    #emit;
    #processes;
    #order = null;
    #hasSent = false;
    #timer = null;

    /**
     * @param {object} options
     * @param {import("./random.js").Random} options.random
     * @param {(frame: object) => void} options.emit
     */
    constructor({ random, emit }) {
        this.#random = random;
        this.#emit = emit;
        let pid = FIRST_PID;
        this.#processes = PROCESSES.map(([name, usualCpu, usualRam, usualGpu = 0]) => {
            pid += random.int(1, MAX_PID_STEP);
            const run_time = random.int(0, MAX_RUN_TIME_S);
            return {
                pid,
                name,
                usualCpu,
                usualRam,
                usualGpu,
                cpu: usualCpu,
                ram: usualRam,
                gpu: usualGpu,
                run_time,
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
            this.#advance(delayMs / 1000);
            this.#send();
            this.#schedule(PROCESS_LIST_INTERVAL_MS);
        }, delayMs);
    }

    #advance(seconds) {
        for (const process of this.#processes) {
            process.cpu = this.#nextCpu(process.usualCpu);
            process.ram = this.#nextRam(process.usualRam);
            process.gpu = this.#nextGpu(process.usualGpu);
            process.run_time += seconds;
        }
    }

    #nextCpu(usual) {
        if (usual === 0) return 0;
        const { burstChance, burstCpu, cpuJitter } = PROCESS_DRIFT;
        const cpu = this.#random.chance(burstChance)
            ? this.#random.between(burstCpu.min, burstCpu.max)
            : usual * this.#random.between(1 - cpuJitter, 1 + cpuJitter);
        return Math.round(cpu * 10) / 10;
    }

    #nextRam(usual) {
        if (usual === null) return null;
        const { ramJitter } = PROCESS_DRIFT;
        return Math.round(usual * this.#random.between(1 - ramJitter, 1 + ramJitter));
    }

    #nextGpu(usual) {
        const { gpuJitter } = PROCESS_DRIFT;
        return Math.round(usual * this.#random.between(1 - gpuJitter, 1 + gpuJitter) * 10) / 10;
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
                    run_time: Math.floor(run_time),
                })
            ),
        });
    }
}
