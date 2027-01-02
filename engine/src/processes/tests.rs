use serde_json::{json, Value};

use super::*;

pub fn sample(pid: u32, cpu: Option<f32>, ram: Option<u64>) -> ProcessSample {
    ProcessSample {
        pid,
        name: format!("process-{pid}"),
        cpu,
        ram,
        gpu: None,
        is_gpu_hidden: false,
        run_time: Some(60),
    }
}

fn parsed(frames: &ProcessFrames, order: ProcessOrder) -> Value {
    serde_json::from_str(&frames.in_order(order)).expect("the frame is JSON")
}

#[test]
fn a_frame_carries_the_documented_fields() {
    let frames =
        ProcessFrames::build(&[sample(7, Some(412.6), Some(5742))]).expect("the samples serialize");
    assert_eq!(
        parsed(&frames, ProcessOrder::Cpu),
        json!({
            "data_type": 6,
            "order": "cpu",
            "total": 1,
            "unreadable": 0,
            "processes": [
                { "pid": 7, "name": "process-7", "cpu": 412.6, "ram": 5742, "run_time": 60 }
            ],
        })
    );
}

#[test]
fn unknown_values_are_sent_as_null() {
    let mut unreadable = sample(7, None, None);
    unreadable.run_time = None;
    let frames = ProcessFrames::build(&[unreadable]).expect("the samples serialize");
    let row = &parsed(&frames, ProcessOrder::Ram)["processes"][0];
    assert_eq!(
        (&row["cpu"], &row["ram"], &row["run_time"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
}

#[test]
fn a_machine_with_a_gpu_sends_its_use_and_an_order_by_it() {
    let using = |pid, gpu| ProcessSample {
        gpu: Some(gpu),
        ..sample(pid, Some(1.0), Some(1))
    };
    let frames = ProcessFrames::build(&[using(1, None), using(2, Some(61.3))])
        .expect("the samples serialize");
    let list = parsed(&frames, ProcessOrder::Gpu);
    assert_eq!(
        (&list["order"], &list["unreadable"]),
        (&json!("gpu"), &json!(0))
    );
    assert_eq!(list["processes"][0]["gpu"], 61.3);
    assert_eq!(list["processes"][1].get("gpu"), Some(&Value::Null));
}

#[test]
fn without_a_gpu_the_list_by_gpu_is_the_one_by_cpu() {
    let frames =
        ProcessFrames::build(&[sample(1, Some(1.0), Some(1))]).expect("the samples serialize");
    assert_eq!(parsed(&frames, ProcessOrder::Gpu)["order"], "cpu");
}

#[test]
fn the_total_counts_processes_beyond_the_listed_rows() {
    let samples: Vec<ProcessSample> = (1..=100)
        .map(|pid| sample(pid, Some(1.0), Some(1)))
        .collect();
    let frames = ProcessFrames::build(&samples).expect("the samples serialize");
    assert_eq!(parsed(&frames, ProcessOrder::Cpu)["total"], 100);
}

#[test]
fn processes_without_access_are_counted_but_new_ones_are_not() {
    let without_access = ProcessSample {
        run_time: None,
        ..sample(1, None, None)
    };
    let new = sample(2, None, Some(1));
    let kernel_thread = sample(3, Some(0.0), None);
    let frames =
        ProcessFrames::build(&[without_access, new, kernel_thread]).expect("the samples serialize");
    assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 1);
    assert_eq!(parsed(&frames, ProcessOrder::Ram)["unreadable"], 1);
}

#[test]
fn processes_whose_gpu_use_is_hidden_are_counted_by_gpu_only() {
    let foreign = ProcessSample {
        gpu: Some(None),
        is_gpu_hidden: true,
        ..sample(1, Some(1.0), Some(1))
    };
    let unaccounted = ProcessSample {
        gpu: Some(None),
        ..sample(2, Some(1.0), Some(1))
    };
    let frames = ProcessFrames::build(&[foreign, unaccounted]).expect("the samples serialize");
    assert_eq!(parsed(&frames, ProcessOrder::Gpu)["unreadable"], 1);
    assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 0);
    assert!(!frames.in_order(ProcessOrder::Gpu).contains("hidden"));
}

#[test]
fn a_process_whose_ram_is_known_without_access_is_missing_by_cpu_only() {
    let protected = ProcessSample {
        run_time: None,
        ..sample(1, None, Some(900))
    };
    let frames = ProcessFrames::build(&[protected]).expect("the samples serialize");
    assert_eq!(parsed(&frames, ProcessOrder::Cpu)["unreadable"], 1);
    assert_eq!(parsed(&frames, ProcessOrder::Ram)["unreadable"], 0);
}

#[test]
fn only_the_documented_orders_are_decoded() {
    let decoded: Vec<Option<ProcessOrder>> = [0, 1, 2, 3, u64::MAX]
        .into_iter()
        .map(ProcessOrder::from_message)
        .collect();
    assert_eq!(
        decoded,
        vec![
            Some(ProcessOrder::Cpu),
            Some(ProcessOrder::Ram),
            Some(ProcessOrder::Gpu),
            None,
            None
        ]
    );
}
