# keepalive-status

Show `keepalived` VRRP status and configuration from the command line —
configured state next to live state, priorities, virtual IPs, sync groups —
similar to `show vrrp`/HSRP status on network gear.

## How it works

- **Configured state** comes from parsing `keepalived.conf` directly
  (default `/etc/keepalived/keepalived.conf`, following `include`
  directives).
- **Live state** comes from signaling the running `keepalived` process and
  reading the dump file(s) it writes in response — the JSON dump
  (`/tmp/keepalived.json`) when the binary was built with JSON support
  (Ubuntu's and RHEL/Rocky's packages both are), otherwise the text DATA
  (`/tmp/keepalived.data`) and STATS (`/tmp/keepalived.stats`) dumps.

Both of those require running as root, or as the same user `keepalived`
runs as — that's a property of `keepalived` itself (it only accepts
signals from, and writes dump files readable by, that user), not a
restriction `keepalive-status` adds. Without that access, `keepalive-status`
falls back to showing configured state only, with a warning explaining why.

**Group members**: each VRRP instance's redundancy-group peers — the
`unicast_peer { ... }` addresses configured for unicast VRRP — are read
from `keepalived.conf` (the live JSON dump doesn't include them, so config
is the reliable source) and shown in the `PEERS` column and in
`show --detail`. `show --detail` also resolves reverse DNS for peer and VIP
addresses on a best-effort, bounded basis (a stalled/unreachable resolver
falls back to showing the bare IP rather than hanging), and enriches
`vrrp_sync_group` member listings with each member's interface and VIPs.

## Usage

```
keepalive-status                  # brief one-shot table (same as `show`)
keepalive-status show --detail    # full per-instance detail + stats
keepalive-status config           # parsed config only, no root required
keepalive-status watch            # live-updating TUI (q to quit, r to refresh)
keepalive-status json             # merged model as JSON, for scripting

  --conf <path>       keepalived.conf location (default /etc/keepalived/keepalived.conf)
  --pid-file <path>   keepalived pid file (auto-detected if omitted)
  --no-signal         don't signal keepalived; parse whatever dump files already exist
```

## Building

```
cargo build --release
```

## Packaging

```
cargo install cargo-deb cargo-generate-rpm
cargo deb                 # target/debian/keepalive-status_*.deb
cargo build --release && cargo generate-rpm   # target/generate-rpm/keepalive-status-*.rpm
```

The `.rpm` should be built on a RHEL9/RHEL10-family host (or in a
`rockylinux`/`almalinux` container) so it links against a glibc baseline
those systems actually have — a binary built on a newer Ubuntu will not
run there (`GLIBC_x.xx not found`).
