use super::*;

#[test]
fn a_reading_fails_only_if_no_gpu_can_be_read() {
    let failed = || Err("lost".to_string());
    let read = |readings: Vec<Result<u8, String>>| known_or_first_error(readings.into_iter());
    assert_eq!(read(vec![failed(), Ok(5)]), Ok(vec![None, Some(5)]));
    assert_eq!(
        read(vec![failed(), Err("other".to_string())]),
        Err("lost".to_string())
    );
}

fn parsed(args: &[&str]) -> Option<(Task, Vec<String>)> {
    parse(args.iter().map(OsString::from))
}

#[test]
fn the_reader_takes_only_what_the_engine_passes() {
    let address = "0000:01:00.0";
    let expected = vec![address.to_string()];
    assert_eq!(parsed(&["check"]), Some((Task::Check, vec![])));
    assert_eq!(parsed(&["loads", address]), Some((Task::Loads, expected)));
    for refused in [
        &[][..],
        &["help"],
        &["loads"],
        &["check", address],
        &["processes", "/etc/passwd"],
        &["processes", address, "0"],
    ] {
        assert_eq!(parsed(refused), None, "{refused:?}");
    }
}

#[test]
fn other_arguments_start_the_engine() {
    for args in [&["engine"][..], &["engine", "check"], &[]] {
        let args = args.iter().map(OsString::from);
        assert!(run_if_asked(args).is_none());
    }
}

#[test]
fn a_load_is_held_back_only_after_the_driver_has_started_a_gpu() {
    let (quick, slow) = (Duration::from_millis(30), Duration::from_secs(2));
    assert!(is_settling(slow, Duration::ZERO));
    assert!(!is_settling(slow, nvidia::SETTLING_TIME));
    assert!(!is_settling(quick, Duration::ZERO));
}
