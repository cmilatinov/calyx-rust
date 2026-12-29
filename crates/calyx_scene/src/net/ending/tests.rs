use super::*;

const SHORT: Duration = Duration::from_millis(40);
const LONG: Duration = Duration::from_millis(14_980);

#[test]
fn a_client_that_was_silent_for_long_is_lost_and_another_left() {
    let ending = |silent| Ending::of_client(DisconnectReason::Transport, silent).to_string();
    assert_eq!(ending(SHORT), "left: it said goodbye (Transport)");
    assert_eq!(ending(LONG), "lost: nothing heard for 15.0 s (Transport)");
    let full = DisconnectReason::ReceivedInvalidChannelId(9);
    let broken = Ending::of_client(full, SHORT);
    assert_eq!(broken.departure, Departure::Lost);
    assert!(broken.to_string().contains("invalid channel 9"));
}

#[test]
fn a_guest_knows_why_its_host_is_gone() {
    use NetcodeDisconnectReason::*;
    for (reason, departure) in [
        (ConnectionTimedOut, Departure::Lost),
        (ConnectionRequestTimedOut, Departure::Lost),
        (DisconnectedByServer, Departure::Left),
        (ConnectionDenied, Departure::Refused),
    ] {
        assert_eq!(Ending::of_host(reason, LONG).departure, departure);
    }
    assert_eq!(
        Ending::of_host(ConnectionTimedOut, LONG).to_string(),
        "lost: nothing heard for 15.0 s (ConnectionTimedOut)"
    );
}

#[test]
fn over_steam_only_the_codes_of_a_goodbye_mean_that_somebody_left() {
    let ending = |code: i32, was_in| {
        let end = Some((code, format!("Code{code}")));
        Ending::over_steam(end, was_in, Duration::from_secs(10))
    };
    assert_eq!(ending(1000, true).departure, Departure::Left);
    assert_eq!(ending(1000, false).departure, Departure::Refused);
    assert_eq!(
        ending(5003, true).to_string(),
        "lost: nothing heard for 10.0 s (Code5003)"
    );
    assert_eq!(ending(2000, true).departure, Departure::Lost);
    assert_eq!(ending(5003, false).departure, Departure::Lost);
    let unknown = Ending::over_steam(None, true, SHORT);
    assert_eq!(unknown.departure, Departure::Lost);
    assert!(unknown.to_string().ends_with("(Steam gave no reason)"));
}
