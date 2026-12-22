//! Integration test: run the headless self-test through the public library API
//! (the same entry point the `rustcraft --self-test` binary uses).

use rc_client::config::ClientConfig;
use rc_client::self_test::run;

#[test]
fn headless_self_test_passes() {
    let config = ClientConfig {
        username: String::from("Integration"),
        self_test: true,
        ..ClientConfig::default()
    };
    let report = run(&config).expect("headless self-test should pass");
    assert!(report.entity_id > 0, "server assigned entity id");
    assert!(report.chunks_received >= 1, "spawn chunk received");
    assert!(report.chunks_received >= 1 && report.chat_echo);
    assert!(report.ticks >= 400, "several hundred ticks simulated");
    assert!(report.broken_block.is_some(), "a block was broken");
    assert!(report.placed_block.is_some(), "a block was placed");
    assert!(report.distance_walked > 0.2, "player walked");
    assert!(report.world_saved, "world saved on shutdown");
    assert!(report.elapsed_secs < 110.0, "self-test stays within budget");
}
