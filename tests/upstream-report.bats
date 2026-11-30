#!/usr/bin/env bats

@test "upstream reports preserve mail and revision evidence" {
  run cargo test --quiet --locked --manifest-path "$BATS_TEST_DIRNAME/../tools/upstream-report/Cargo.toml"
  [ "$status" -eq 0 ]
}
