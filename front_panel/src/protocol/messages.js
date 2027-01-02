/**
 * Wire contract with the engine. This is the only module that spells frame
 * field names or request strings; everything else goes through these
 * constants and validators.
 *
 * Client -> engine: `{ "type": <REQUEST_TYPE>, "message": <non-negative int> }`
 * Engine -> client: every frame carries `data_type`; see DATA_TYPE. Values of
 * FIRST_STREAM_CHANNEL and above are container output channels (see ./channels.js).
 */

export const DATA_TYPE = Object.freeze({
    TOPOLOGY: 0,
    STATS: 1,
    SYSTEM_INFO: 2,
    LOG_LIST: 3,
    LOG_DATA: 4,
    CONTAINER_LIST: 5,
    PROCESS_LIST: 6,
});

export const REQUEST_TYPE = Object.freeze({
    START_LOG: "start_log",
    GET_LOG_LIST: "get_log_list",
    GET_LOG_DATA: "get_log_data",
    GET_CONTAINERS: "get_containers",
    START_CONTAINER_OUTPUT: "start_container_output",
    STOP_CONTAINER_OUTPUT: "stop_container_output",
    START_PROCESS_LIST: "start_process_list",
    STOP_PROCESS_LIST: "stop_process_list",
});

/** What a process list is sorted by, heaviest first. */
export const PROCESS_ORDER = Object.freeze({ CPU: "cpu", RAM: "ram", GPU: "gpu" });

/**
 * The `message` of a START_PROCESS_LIST request for each order. Only an engine
 * that announces `has_process_gpu` knows the one by GPU.
 */
export const PROCESS_ORDER_MESSAGE = Object.freeze({
    [PROCESS_ORDER.CPU]: 0,
    [PROCESS_ORDER.RAM]: 1,
    [PROCESS_ORDER.GPU]: 2,
});

/** Fields of a system info frame in wire order, which is also the display order. */
export const SYSTEM_INFO_FIELDS = Object.freeze([
    "system_name",
    "kernel_version",
    "cpu_arch",
    "os_version",
    "host_name",
    "uptime",
    "docker",
]);

const PROCESS_ORDERS = new Set(Object.values(PROCESS_ORDER));
const REQUEST_TYPES = new Set(Object.values(REQUEST_TYPE));

/** The engine encodes `message` as u64; this is the largest exactly representable value here. */
export const MAX_MESSAGE_VALUE = Number.MAX_SAFE_INTEGER;

/** Longest recording the panel lets the operator request, in hours (30 days). */
export const MAX_LOG_HOURS = 720;

export function isRequestType(type) {
    return REQUEST_TYPES.has(type);
}

export function isValidMessageValue(value) {
    return Number.isInteger(value) && value >= 0 && value <= MAX_MESSAGE_VALUE;
}

/**
 * Serializes a request. Returns `null` when the inputs violate the contract.
 * @param {string} type
 * @param {number} message
 */
export function encodeRequest(type, message) {
    if (!isRequestType(type) || !isValidMessageValue(message)) {
        return null;
    }
    return JSON.stringify({ type, message });
}

// ---------------------------------------------------------------------------
// Frame validation
// ---------------------------------------------------------------------------

const isNumber = (v) => typeof v === "number" && Number.isFinite(v);
const isPositive = (v) => isNumber(v) && v > 0;
const isCount = (v) => Number.isInteger(v) && v >= 0;
const isString = (v) => typeof v === "string";
const isBoolean = (v) => typeof v === "boolean";
const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const isNullableAmount = (v) => v === null || (isNumber(v) && v >= 0);
const isNumberArray = (v) => Array.isArray(v) && v.every(isNumber);
const isNullableNumberArray = (v) => Array.isArray(v) && v.every((n) => n === null || isNumber(n));
const isStringMap = (v) => isObject(v) && Object.values(v).every(isString);
const isSeries = (v) =>
    Array.isArray(v) && v.every((p) => isObject(p) && isString(p.time_stamp) && isNumber(p.value));

function invalid(reason) {
    return { ok: false, reason };
}

function valid(frame) {
    return { ok: true, frame };
}

/** An optional per-disk °C array: one number or null for every disk. */
function isPerDisk(values, disks) {
    return isNullableNumberArray(values) && values.length === disks.length;
}

function isBattery(v) {
    return (
        isObject(v) &&
        isNumber(v.percent) &&
        v.percent >= 0 &&
        v.percent <= 100 &&
        isBoolean(v.external_power) &&
        isBoolean(v.charging)
    );
}

/** `null` marks a GPU whose model the engine does not know. */
function isGpu(v) {
    return isObject(v) && (v.name === null || isString(v.name));
}

function validateTopology(f) {
    if (!Number.isInteger(f.num_cpus) || f.num_cpus < 1) return invalid("num_cpus");
    if (!isNumberArray(f.disks_space)) return invalid("disks_space");
    if (!isNumber(f.init_ram_total) || f.init_ram_total <= 0) return invalid("init_ram_total");
    if (!Array.isArray(f.temp_sensors)) return invalid("temp_sensors");
    for (const sensor of f.temp_sensors) {
        if (!isObject(sensor) || !isString(sensor.label)) return invalid("temp_sensors[].label");
        if (
            sensor.critical !== undefined &&
            sensor.critical !== null &&
            !isNumber(sensor.critical)
        ) {
            return invalid("temp_sensors[].critical");
        }
    }
    if (f.disks_temp_warning !== undefined && !isPerDisk(f.disks_temp_warning, f.disks_space)) {
        return invalid("disks_temp_warning");
    }
    if (f.has_battery !== undefined && !isBoolean(f.has_battery)) return invalid("has_battery");
    if (f.gpus !== undefined && !(Array.isArray(f.gpus) && f.gpus.every(isGpu))) {
        return invalid("gpus");
    }
    if (f.has_process_gpu !== undefined && !isBoolean(f.has_process_gpu)) {
        return invalid("has_process_gpu");
    }
    return valid(f);
}

function validateStats(f) {
    if (!isNumberArray(f.cpu_usage)) return invalid("cpu_usage");
    if (!isNumber(f.ram_used)) return invalid("ram_used");
    if (!isNumberArray(f.disks_used_space)) return invalid("disks_used_space");
    if (!isNumber(f.network_received)) return invalid("network_received");
    if (!isNumber(f.network_transmitted)) return invalid("network_transmitted");
    if (f.network_interval_ms !== undefined && !isPositive(f.network_interval_ms)) {
        return invalid("network_interval_ms");
    }
    if (!isNumber(f.uptime)) return invalid("uptime");
    if (f.temperatures !== undefined && !isNumberArray(f.temperatures))
        return invalid("temperatures");
    if (
        f.disks_temperatures !== undefined &&
        !isPerDisk(f.disks_temperatures, f.disks_used_space)
    ) {
        return invalid("disks_temperatures");
    }
    if (f.battery !== undefined && f.battery !== null && !isBattery(f.battery)) {
        return invalid("battery");
    }
    if (f.gpu_usage !== undefined && !isNullableNumberArray(f.gpu_usage)) {
        return invalid("gpu_usage");
    }
    return valid(f);
}

function validateSystemInfo(f) {
    for (const [key, value] of Object.entries(f)) {
        if (key === "data_type") continue;
        if (!isString(value) && !isNumber(value)) return invalid(`system_info.${key}`);
    }
    return valid(f);
}

function validateLogList(f) {
    return isStringMap(f.log_list) ? valid(f) : invalid("log_list");
}

function validateLogData(f) {
    const cnr = f.cnr_data;
    const net = f.net_data;
    if (!isObject(cnr) || !isSeries(cnr.cpu) || !isSeries(cnr.ram)) return invalid("cnr_data");
    if (!isObject(net) || !isObject(net.network)) return invalid("net_data");
    if (!isSeries(net.network.down) || !isSeries(net.network.up))
        return invalid("net_data.network");
    return valid(f);
}

function validateContainerList(f) {
    return isStringMap(f.list) ? valid(f) : invalid("list");
}

/** `null` marks a value the engine could not read. */
function isProcess(v) {
    return (
        isObject(v) &&
        isCount(v.pid) &&
        isString(v.name) &&
        isNullableAmount(v.cpu) &&
        isNullableAmount(v.ram) &&
        (v.gpu === undefined || isNullableAmount(v.gpu)) &&
        isNullableAmount(v.run_time)
    );
}

function validateProcessList(f) {
    if (!PROCESS_ORDERS.has(f.order)) return invalid("order");
    if (!isCount(f.total)) return invalid("total");
    if (!isCount(f.unreadable)) return invalid("unreadable");
    if (!Array.isArray(f.processes) || !f.processes.every(isProcess)) return invalid("processes");
    return valid(f);
}

const VALIDATORS = Object.freeze({
    [DATA_TYPE.TOPOLOGY]: validateTopology,
    [DATA_TYPE.STATS]: validateStats,
    [DATA_TYPE.SYSTEM_INFO]: validateSystemInfo,
    [DATA_TYPE.LOG_LIST]: validateLogList,
    [DATA_TYPE.LOG_DATA]: validateLogData,
    [DATA_TYPE.CONTAINER_LIST]: validateContainerList,
    [DATA_TYPE.PROCESS_LIST]: validateProcessList,
});

/** A container output line on a stream channel: `{ data_type: <channel>, log_line }`. */
export function isStreamFrame(frame) {
    return isObject(frame) && Number.isInteger(frame.data_type) && isString(frame.log_line);
}

/**
 * Parses raw socket text into an object with an integer `data_type`.
 * @param {string} raw
 */
export function parseFrame(raw) {
    let frame;
    try {
        frame = JSON.parse(raw);
    } catch {
        return invalid("json");
    }
    if (!isObject(frame) || !Number.isInteger(frame.data_type) || frame.data_type < 0) {
        return invalid("data_type");
    }
    return valid(frame);
}

/**
 * Checks a known frame type against its shape. Unknown types pass through
 * unvalidated so the dispatcher can decide what to do with them.
 */
export function validateFrame(frame) {
    const validator = VALIDATORS[frame.data_type];
    return validator ? validator(frame) : valid(frame);
}

export function hasValidator(dataType) {
    return Object.prototype.hasOwnProperty.call(VALIDATORS, dataType);
}
