use re_honda_protocol::UdsClient;
use re_honda_transport::mock::MockTransport;
use re_honda_transport::{CanFrame, CanTransport, ChannelConfig};

fn mock(replies: &[&[u8]]) -> MockTransport {
    let mut m = MockTransport::new();
    m.open(&ChannelConfig::default()).unwrap();
    for p in replies {
        let mut d = vec![p.len() as u8];
        d.extend_from_slice(p);
        d.resize(8, 0);
        m.push_rx_frame(CanFrame { id: 0x18DAF110, data: d, is_extended: true });
    }
    m
}

fn erase(result: &[u8]) -> bool {
    let mut m = mock(&[&[0x71, 0x01, 0xFF, 0x00], result]);
    UdsClient::for_ecu(&mut m, 0x10).erase_flash(0xFF00, 1, 0).is_ok()
}

fn check(reply: &[u8]) -> bool {
    let mut m = mock(&[reply]);
    UdsClient::for_ecu(&mut m, 0x10).check_programming_dependencies(0xFF01).is_ok()
}

#[test]
fn erase_accepts_only_explicit_success() {
    assert!(erase(&[0x71, 0x03, 0xFF, 0x00, 0x00]));
    assert!(!erase(&[0x71, 0x03, 0xFF, 0x00, 0x02])); // failure status
    assert!(!erase(&[0x71, 0x03, 0xFF, 0x00])); // no status
    assert!(!erase(&[0x71, 0x03, 0xFF, 0x00, 0x01])); // never finishes
    assert!(!erase(&[0x71, 0x03, 0xFF, 0x01, 0x00])); // wrong routine echoed
    assert!(!erase(&[0x7F, 0x31, 0x24])); // requestSequenceError
}

#[test]
fn dependency_check_accepts_only_explicit_success() {
    assert!(check(&[0x71, 0x01, 0xFF, 0x01, 0x00]));
    assert!(!check(&[0x71, 0x01, 0xFF, 0x01, 0x01]));
    assert!(!check(&[0x71, 0x01, 0xFF, 0x01]));
}
