use super::*;

#[test]
fn a_tool_that_hangs_after_it_lost_the_connection_is_ended() {
    let mut tool = Command::new(std::env::current_exe().unwrap());
    let name = "colab::tests::a_tool_that_hangs";
    tool.args([name, "--exact", "--ignored", "--nocapture"]);
    let started = std::time::Instant::now();
    let (finished, said) = watch(tool).unwrap();
    assert!(!finished && said.contains(LOST), "{said}");
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
#[ignore = "runs until the test that starts it stops it"]
fn a_tool_that_hangs() {
    println!("RuntimeError: {LOST}.");
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn units_are_read_from_what_colab_prints() {
    let said = "Current balance: 1,198.25 compute units\nUsage rate: 2.73/hr\n\
                Active assignments: 2\n";
    let units = Units {
        balance: 1198.25,
        sessions: 2,
    };
    assert_eq!(parse_units(said), Ok(units));
    assert!(parse_units("Sign in first").is_err());
}
