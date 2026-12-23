# Monocle

[![Rust](https://github.com/bgpkit/monocle/actions/workflows/rust.yml/badge.svg)](https://github.com/bgpkit/monocle/actions/workflows/rust.yml)
[![Crates.io](https://img.shields.io/crates/v/monocle)](https://crates.io/crates/monocle)
[![Docs.rs](https://docs.rs/monocle/badge.svg)](https://docs.rs/monocle)
[![License](https://img.shields.io/crates/l/monocle)](https://raw.githubusercontent.com/bgpkit/monocle/main/LICENSE)

See through all Border Gateway Protocol (BGP) data with a monocle.

![](https://spaces.bgpkit.org/assets/monocle/monocle-emoji.png)

## Table of Contents

- [Install](#install)
  - [Using `cargo`](#using-cargo)
  - [Using `homebrew` on macOS](#using-homebrew-on-macos)
  - [Using `cargo-binstall`](#using-cargo-binstall)
- [Library Usage](#library-usage)
- [Documentation](#documentation)
- [Usage](#usage)
  - [`monocle parse`](#monocle-parse)
    - [Output Format](#output-format)
    - [Filter Files](#filter-files)
  - [`monocle search`](#monocle-search)
  - [`monocle watch`](#monocle-watch)
  - [`monocle rib`](#monocle-rib)
  - [`monocle time`](#monocle-time)
  - [`monocle inspect`](#monocle-inspect)
  - [`monocle country`](#monocle-country)
  - [`monocle as2rel`](#monocle-as2rel)
  - [`monocle pfx2as`](#monocle-pfx2as)
  - [`monocle rpki`](#monocle-rpki)
    - [`monocle rpki validate`](#monocle-rpki-validate)
    - [`monocle rpki roas`](#monocle-rpki-roas)
    - [`monocle rpki aspas`](#monocle-rpki-aspas)
  - [`monocle ip`](#monocle-ip)
  - [`monocle config`](#monocle-config)
  - [`monocle server`](#monocle-server)

## Install

### Using `cargo`

```bash
cargo install monocle
```

### Using `homebrew` on macOS

```bash
brew install monocle
```

### Using [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall)

Install `cargo-binstall` first:

```bash
cargo install cargo-binstall
```

Then install `monocle` using `cargo binstall`

```bash
cargo binstall monocle
```

### Using Docker

Pull the pre-built image or build locally:

```bash
# Build the image locally
docker build -t bgpkit/monocle:latest .

# Or use docker compose
docker compose build
```

Run monocle commands:

```bash
# Show help
docker run --rm bgpkit/monocle:latest --help

# Run a command (e.g., inspect an ASN)
docker run --rm bgpkit/monocle:latest inspect 13335

# Stream live BGP messages from RIS Live
docker run --rm bgpkit/monocle:latest watch --host rrc00 --origin-asn 13335

# Run with persistent data directory
docker run --rm -v monocle-data:/data bgpkit/monocle:latest inspect 13335

# Start the HTTP/SSE server; `server` is also the default command, so
# `docker run -p 8080:8080 -v monocle-data:/data bgpkit/monocle:latest` is equivalent
docker run --rm -p 8080:8080 -v monocle-data:/data bgpkit/monocle:latest server --address 0.0.0.0 --port 8080

# Using docker compose for server mode
docker compose up -d
curl http://localhost:8080/health
```

## Library Usage

Monocle can also be used as a library in your Rust projects. Add it to your `Cargo.toml`:

```toml
[dependencies]
# Default: full CLI binary with all features
monocle = "1.6"

# Library only - all lenses and database operations
monocle = { version = "1.6", default-features = false, features = ["lib"] }

# Library + HTTP server
monocle = { version = "1.6", default-features = false, features = ["server"] }
```

### Feature Tiers

Monocle uses a simplified feature system with three options:

| Feature | Description | Implies |
|---------|-------------|---------|
| `lib` | Complete library (database + all lenses + display) | - |
| `server` | HTTP/SSE server for programmatic API access | `lib` |
| `cli` (default) | Full CLI binary with all functionality | `lib`, `server` |

### Documentation

The following documentation files are available in the repository:

| File | Description |
|------|-------------|
| [`README.md`](README.md) (this file) | User-facing CLI and library overview |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Overall project structure and design principles |
| [`DEVELOPMENT.md`](DEVELOPMENT.md) | Contributor guide for adding lenses and fixing bugs |
| [`AGENTS.md`](AGENTS.md) | AI coding agent guidelines and code style |
| [`CHANGELOG.md`](CHANGELOG.md) | Version history and breaking changes |
| [`src/server/README.md`](src/server/README.md) | HTTP/SSE API specification |
| [`src/lens/README.md`](src/lens/README.md) | Lens module patterns and conventions |
| [`src/database/README.md`](src/database/README.md) | Database module overview |
| [`examples/README.md`](examples/README.md) | Usage examples by feature tier |

### Architecture

The library is organized into the following core modules:

- **`database`**: All database functionality (requires `lib` feature)
  - `core`: Connection management and schema definitions
  - `session`: One-time storage for search results
  - `monocle`: Main monocle database with ASInfo, AS2Rel, RPKI, and Pfx2as caching

- **`lens`**: High-level business logic (requires `lib` feature)
  - `time`: Time parsing and formatting lens
  - `country`: Country code/name lookup lens
  - `ip`: IP information lookup lens
  - `parse`: MRT file parsing lens with progress tracking
  - `search`: BGP message search lens with progress tracking
  - `rpki`: RPKI validation and data lens
  - `pfx2as`: Prefix-to-AS mapping types
  - `as2rel`: AS-level relationships lens
  - `inspect`: Unified AS/prefix inspection lens

- **`server`**: HTTP/SSE API server (requires `server` feature)

For detailed architecture documentation, see [`ARCHITECTURE.md`](ARCHITECTURE.md).

### Example: Using Lenses

```rust
use monocle::database::MonocleDatabase;
use monocle::lens::inspect::{InspectLens, InspectQueryOptions};

fn main() -> anyhow::Result<()> {
    // Open the monocle database
    let db = MonocleDatabase::open_in_dir("~/.local/share/monocle")?;
    
    // Create a lens
    let lens = InspectLens::new(&db);
    
    // Query AS information
    let options = InspectQueryOptions::default();
    let results = lens.query_asn(13335, &options)?;
    
    println!("AS{}: {}", results.asn, results.name.unwrap_or_default());
    
    Ok(())
}
```

### Example: Parse MRT Files with Progress

```rust
use monocle::lens::parse::{ParseLens, ParseFilters, ParseProgress};
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let lens = ParseLens::new();
    let filters = ParseFilters::default();
    
    // Define a progress callback
    let callback = Arc::new(|progress: ParseProgress| {
        match progress {
            ParseProgress::Started { file_path } => {
                eprintln!("Started parsing: {}", file_path);
            }
            ParseProgress::Update { messages_processed, rate, .. } => {
                eprintln!("Processed {} messages ({:.0} msg/s)", 
                    messages_processed, rate.unwrap_or(0.0));
            }
            ParseProgress::Completed { total_messages, duration_secs, .. } => {
                eprintln!("Completed: {} messages in {:.2}s", total_messages, duration_secs);
            }
        }
    });
    
    // Parse with progress tracking
    let elems = lens.parse_with_progress(
        &filters, 
        "path/to/file.mrt", 
        Some(callback)
    )?;
    
    for elem in elems {
        println!("{:?}", elem);
    }
    
    Ok(())
}
```

## Usage

Subcommands:

- `parse`: parse individual MRT files
- `search`: search for matching messages from all available public MRT files
- `rib`: reconstruct final RIB state at one or more arbitrary timestamps
- `server`: start a HTTP/SSE server for programmatic access
- `inspect`: unified AS and prefix information lookup
- `country`: utility to look up country name and code
- `time`: utility to convert time between unix timestamp and RFC3339 string
- `as2rel`: AS-level relationship lookup between ASNs
- `pfx2as`: prefix-to-ASN mapping lookup with RPKI validation
- `rpki`: RPKI validation and ROA/ASPA listing
- `ip`: IP information lookup
- `config`: configuration display and database management (refresh, backup, sources)

### Global Options

All commands support the following global options:

- `--format <FORMAT>`: Output format (table, markdown, json, json-pretty, json-line, psv)
- `--json`: Shortcut for `--format json-pretty`
- `--debug`: Print debug information

Top-level help menu:

```text
➜  monocle --help
A commandline application to search, parse, and process BGP information in public sources.


Usage: monocle [OPTIONS] <COMMAND>

Commands:
  parse    Parse individual MRT files given a file path, local or remote
  search   Search BGP messages from all available public MRT files
  rib      Reconstruct final RIB state at one or more arbitrary timestamps
  server   Start the Monocle HTTP service (REST: /api/v1, search stream: /api/v1/search/stream)
  inspect  Unified AS and prefix information lookup
  country  Country name and code lookup utilities
  time     Time conversion utilities
  rpki     RPKI utilities
  ip       IP information lookup
  as2rel   AS-level relationship lookup between ASNs
  pfx2as   Prefix-to-ASN mapping lookup
  config   Show monocle configuration, data paths, and database management
  help     Print this message or the help of the given subcommand(s)

Options:
  -c, --config <CONFIG>  configuration file path (default: $XDG_CONFIG_HOME/monocle/monocle.toml)
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

### `monocle parse`

Parsing a single MRT file given a local path or a remote URL.

```text
➜  monocle parse --help
Parse individual MRT files given a file path, local or remote

Usage: monocle parse [OPTIONS] <FILE>

Arguments:
  <FILE>
          File path to an MRT file or Cisco `sh ip bgp` text dump, local or remote. Format is auto-detected: binary MRT vs plaintext BGP table dump

Options:
      --pretty
          Pretty-print JSON output

      --debug
          Print debug information

  -M, --mrt-path <MRT_PATH>
          MRT output file path

      --format <FORMAT>
          Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)

      --mrt-type <TYPE>
          MRT output subtype: `rib` for TABLE_DUMP_V2 RIB entries, `updates` for BGP4MP messages. Default: auto-inferred (`rib` for text dumps, `updates` for MRT files)

          Possible values:
          - rib:     TABLE_DUMP_V2 RIB entries (peer-index-table + per-prefix RIB)
          - updates: BGP4MP individual update messages

  -f, --fields <FIELDS>
          Comma-separated list of fields to output. Available fields: type, timestamp, peer_ip, peer_asn, prefix, path_id, as_path, origin_asns, origin, next_hop, local_pref, med, communities, atomic, aggr_asn, aggr_ip, only-to-customer, collector
          
          [default: fields as listed, except path_id, origin_asns, only-to-customer, collector; JSON: all fields but collector]

      --json
          Output as JSON objects (shortcut for --format json-pretty)

      --no-update
          Disable automatic database updates (use existing cached data only)

      --order-by <ORDER_BY>
          Order output by field (enables buffering)

          Possible values:
          - timestamp: Order by timestamp (default)
          - prefix:    Order by network prefix
          - peer_ip:   Order by peer IP address
          - peer_asn:  Order by peer AS number
          - as_path:   Order by AS path (string comparison)
          - next_hop:  Order by next hop IP address

      --order <ORDER>
          Order direction (asc or desc, default: asc)

          Possible values:
          - asc:  Ascending order (smallest/oldest first)
          - desc: Descending order (largest/newest first)
          
          [default: asc]

      --time-format <TIME_FORMAT>
          Timestamp output format (unix or rfc3339), applied to all output formats including JSON

          Possible values:
          - unix:    Unix timestamp (integer or float) - default for backward compatibility
          - rfc3339: RFC3339/ISO 8601 format (e.g., "2023-10-11T15:00:00Z")
          
          [default: unix]

      --filter-file <PATH>
          Load filters from a JSON file (prefixes, origin_asns, peer_asns, etc.) Merged with CLI filter flags (AND across dimensions, union within each)

      --prefix-file <PATH>
          Load a newline-delimited list of prefixes from a file Lines starting with # and blank lines are ignored

  -o, --origin-asn <ORIGIN_ASN>
          Filter by origin AS Number(s), comma-separated. Prefix with ! to exclude

  -p, --prefix <PREFIX>
          Filter by network prefix(es), comma-separated. Prefix with ! to exclude

  -s, --include-super
          Include super-prefixes when filtering

  -S, --include-sub
          Include sub-prefixes when filtering

  -j, --peer-ip <PEER_IP>
          Filter by peer IP address(es)

  -J, --peer-asn <PEER_ASN>
          Filter by peer ASN(s), comma-separated. Prefix with ! to exclude

  -C, --community <COMMUNITIES>
          Filter by BGP community value(s), comma-separated (`A:B` or `A:B:C`). Each part can be a number or `*` wildcard (e.g., `*:100`, `13335:*`, `57866:104:31`). Prefix with ! to exclude
          
          [alias: --communities]

  -m, --elem-type <ELEM_TYPE>
          Filter by elem type: announce (a) or withdraw (w)

          Possible values:
          - a: BGP announcement
          - w: BGP withdrawal

  -t, --start-ts <START_TS>
          Filter by start unix timestamp inclusive
          
          [alias: --ts-start]

  -T, --end-ts <END_TS>
          Filter by end unix timestamp inclusive
          
          [alias: --ts-end]

  -d, --duration <DURATION>
          Duration from the start-ts or end-ts, e.g. 1h

  -a, --as-path <AS_PATH>
          Filter by AS path regex string

      --filter <KEY=VALUE>
          Apply a bgpkit-parser filter expression (`key=value` or `key!=value`). May be specified multiple times. Time filter keys are rejected; use `--start-ts`, `--end-ts`, and `--duration` instead

      --only-to-customer <ONLY_TO_CUSTOMER>
          Filter by only-to-customer ASN (RFC 9234). Use `*`/`!*` for presence. Maps to the bgpkit-parser filter key `otc` internally
          
          [alias: --otc]

      --next-hop <NEXT_HOP>
          Filter by next-hop IP address. Use `*`/`!*` for presence

      --origin <ORIGIN>
          Filter by ORIGIN attribute: igp, egp, or incomplete. Use `*`/`!*` for presence

      --local-pref <LOCAL_PREF>
          Filter by LOCAL_PREF value. Use `*`/`!*` for presence
          
          [alias: --lp]

      --med <MED>
          Filter by MED value. Use `*`/`!*` for presence

      --atomic-aggregate <ATOMIC_AGGREGATE>
          Filter by atomic-aggregate flag: true or false
          
          [possible values: true, false]

      --aggr-asn <AGGR_ASN>
          Filter by aggregator ASN. Use `*`/`!*` for presence

      --aggr-ip <AGGR_IP>
          Filter by aggregator IP address. Use `*`/`!*` for presence

      --peer-bgp-id <PEER_BGP_ID>
          Filter by peer BGP identifier (router ID). Use `*`/`!*` for presence
          
          [alias: --peer-router-id]

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

#### Multi-value Filters

The `parse` and `search` commands support filtering by multiple values with OR logic:

```bash
# Match elements from ANY of the specified origin ASNs
monocle parse file.mrt -o 13335,15169,8075

# Match ANY of the specified prefixes
monocle parse file.mrt -p 1.1.1.0/24,8.8.8.0/24

# Match elements from ANY of the specified peer ASNs
monocle parse file.mrt -J 174,2914
```

#### Negative Filters

Use the `!` prefix to exclude values:

```bash
# Exclude elements from AS13335
monocle parse file.mrt -o '!13335'

# Exclude elements from AS13335 AND AS15169
monocle parse file.mrt -o '!13335,!15169'
```

Note: Cannot mix positive and negative values in the same filter.

#### Filter Files

For large filter sets that exceed command-line argument limits, or for reusable
filter definitions, use `--filter-file` (JSON) or `--prefix-file` (newline text).

**`--prefix-file`** — a plain text file with one prefix per line. Blank lines and
`#` comments are ignored. This is the most ergonomic option for the common
RIB-extract → filter-updates workflow:

```bash
# Step 1: Extract prefix list from a RIB dump
monocle parse -o 64496 rib.gz | cut -d'|' -f5 | sort -u > prefixes.txt

# Step 2: Filter subsequent updates using the prefix file
monocle parse --prefix-file prefixes.txt updates.gz
```

Prefix file format:

```text
# Prefixes originated by AS64496 (extracted from RIB)
192.0.2.0/24
198.51.100.0/24

# IPv6 prefixes
2001:db8::/32
```

**`--filter-file`** — a structured JSON file supporting all filter dimensions:

```json
{
  "prefixes": ["192.0.2.0/24", "2001:db8::/32"],
  "origin_asns": ["64496"],
  "peer_asns": ["174", "6939"],
  "communities": ["64496:100", "*:200"],
  "as_path_regex": "174 64496$",
  "elem_type": "w",
  "include_sub": true,
  "start_ts": "2025-01-01T00:00:00Z",
  "end_ts": "2025-01-01T01:00:00Z"
}
```

All fields are optional — include only the dimensions you need. String-typed
fields use the same syntax as CLI flags, including `!` prefix for negation.

**Combining with CLI flags** — file-based filters merge with CLI filter flags.
Within each dimension, values are unioned (OR logic). For example:

```bash
# CLI prefix + file prefixes are unioned
monocle parse -p 10.0.0.0/8 --filter-file filters.json updates.gz
```

For scalar fields (`as_path_regex`, `elem_type`, time fields), CLI flags take
precedence over file values. Boolean flags (`include_super`, `include_sub`)
are OR-ed.

**Using both file types together**:

```bash
monocle parse \
  --filter-file as_filters.json \
  --prefix-file extra_prefixes.txt \
  updates.gz
```

Prefixes from both sources are unioned into a single prefix filter.

#### Field Selection

Use `-f` or `--fields` to select which columns to display:

```bash
# Show only prefix, as_path, and origin
monocle parse file.mrt -f prefix,as_path,origin

# Available fields: type, timestamp, peer_ip, peer_asn, prefix, path_id, as_path,
#   origin_asns, origin, next_hop, local_pref, med, communities, atomic, aggr_asn,
#   aggr_ip, only-to-customer, collector
```

#### Output Sorting

Use `--order-by` and `--order` to sort the output:

```bash
# Sort by timestamp ascending (default)
monocle parse file.mrt --order-by timestamp

# Sort by prefix descending
monocle parse file.mrt --order-by prefix --order desc
```

#### Timestamp Format

Use `--time-format` to change timestamp output format (applies to all output formats
including `json`, `json-line`, and `json-pretty`):

```bash
# Unix timestamp (default) — numeric `timestamp` field in JSON
monocle parse file.mrt --time-format unix

# RFC3339/ISO 8601 format — string `timestamp` field in JSON
monocle parse file.mrt --time-format rfc3339
```

Example: parse a remote MRT file and show only announcements for a specific prefix:

```text
➜  monocle parse https://data.ris.ripe.net/rrc00/2024.01/updates.20240101.0000.gz \
    -p 1.1.1.0/24 -m a | head -5
┌──────────┬─────────────────────┬───────────────────────────┬──────────┬────────────┬───────────────────────────────────────────┬────────┬─────────────┬───────────────────────────┬────────────┬─────┬─────────────┬────────┬──────────┬─────────┬──────────────────┬─────────┬────────────┬───────────┐
│ type     │ timestamp           │ peer_ip                   │ peer_asn │ prefix     │ as_path                                   │ origin │ origin_asns │ next_hop                  │ local_pref │ med │ communities │ atomic │ aggr_asn │ aggr_ip │ only_to_customer │ unknown │ deprecated │ collector │
├──────────┼─────────────────────┼───────────────────────────┼──────────┼────────────┼───────────────────────────────────────────┼────────┼─────────────┼───────────────────────────┼────────────┼─────┼─────────────┼────────┼──────────┼─────────┼──────────────────┼─────────┼────────────┼───────────┤
│ announce │ 2024-01-01 00:00:44 │ 2001:7f8:4::9d85:1        │ 40325    │ 1.1.1.0/24 │ 40325 13335                               │ IGP    │ 13335       │ 2001:7f8:4::9d85:1        │            │     │             │ false  │          │         │                  │         │            │           │
│ announce │ 2024-01-01 00:00:50 │ 2001:7f8:4::3:2e8b:1      │ 208571   │ 1.1.1.0/24 │ 208571 6939 13335                         │ IGP    │ 13335       │ 2001:7f8:4::3:2e8b:1      │            │     │             │ false  │          │         │                  │         │            │           │
```

#### Output Format

The output contains the following fields:

| Field | Description |
|-------|-------------|
| `type` | Message type: `announce` or `withdraw` |
| `timestamp` | Message timestamp in UTC |
| `peer_ip` | IP address of the BGP peer |
| `peer_asn` | ASN of the BGP peer |
| `peer_bgp_id` | BGP Identifier (Router ID) of the peer, when available |
| `prefix` | Network prefix being announced/withdrawn |
| `as_path` | AS path (space-separated) |
| `origin` | Origin type: IGP, EGP, or INCOMPLETE |
| `origin_asns` | Origin AS number(s) |
| `next_hop` | Next hop IP address |
| `local_pref` | Local preference value |
| `med` | Multi-exit discriminator |
| `communities` | BGP communities |
| `atomic` | Atomic aggregate flag |
| `aggr_asn` | Aggregator ASN |
| `aggr_ip` | Aggregator IP |
| `only_to_customer` | OTC attribute (RFC 9234). Select it with `--fields only-to-customer`; the JSON/PSV key is `only_to_customer` |
| `unknown` | Unknown attributes |
| `deprecated` | Deprecated attributes |
| `collector` | Collector name (for search results) |

JSON output example:

```json
{
  "type": "announce",
  "timestamp": "2024-01-01T00:00:44Z",
  "peer_ip": "2001:7f8:4::9d85:1",
  "peer_asn": 40325,
  "peer_bgp_id": "192.0.2.254",
  "prefix": "1.1.1.0/24",
  "as_path": "40325 13335",
  "origin": "IGP",
  "origin_asns": [13335],
  "next_hop": "2001:7f8:4::9d85:1",
  "local_pref": null,
  "med": null,
  "communities": [],
  "atomic": false,
  "aggr_asn": null,
  "aggr_ip": null,
  "only_to_customer": null,
  "unknown": null,
  "deprecated": null,
  "collector": null
}
```

### `monocle search`

Search for BGP messages from all available public MRT files using [BGPKIT Broker](https://github.com/bgpkit/bgpkit-broker).

```text
➜  monocle search --help
Search BGP messages from all available public MRT files

Usage: monocle search [OPTIONS]

Options:
      --dry-run
          Dry-run, do not download or parse

      --debug
          Print debug information

      --sqlite-path <SQLITE_PATH>
          SQLite output file path

      --format <FORMAT>
          Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)

  -M, --mrt-path <MRT_PATH>
          MRT output file path

      --json
          Output as JSON objects (shortcut for --format json-pretty)

      --sqlite-reset
          SQLite reset database content if exists

      --broker-files
          Output matching broker files (URLs) and exit without searching

      --no-update
          Disable automatic database updates (use existing cached data only)

  -f, --fields <FIELDS>
          Comma-separated list of fields to output. Available fields: type, timestamp, peer_ip, peer_asn, prefix, path_id, as_path, origin_asns, origin, next_hop, local_pref, med, communities, atomic, aggr_asn, aggr_ip, only-to-customer, collector
          
          [default: fields as listed, except path_id, origin_asns, only-to-customer]

      --order-by <ORDER_BY>
          Order output by field (enables buffering)

          Possible values:
          - timestamp: Order by timestamp (default)
          - prefix:    Order by network prefix
          - peer_ip:   Order by peer IP address
          - peer_asn:  Order by peer AS number
          - as_path:   Order by AS path (string comparison)
          - next_hop:  Order by next hop IP address

      --order <ORDER>
          Order direction (asc or desc, default: asc)

          Possible values:
          - asc:  Ascending order (smallest/oldest first)
          - desc: Descending order (largest/newest first)
          
          [default: asc]

      --time-format <TIME_FORMAT>
          Timestamp output format (unix or rfc3339), applied to all output formats including JSON

          Possible values:
          - unix:    Unix timestamp (integer or float) - default for backward compatibility
          - rfc3339: RFC3339/ISO 8601 format (e.g., "2023-10-11T15:00:00Z")
          
          [default: unix]

      --filter-file <PATH>
          Load filters from a JSON file (prefixes, origin_asns, peer_asns, etc.) Merged with CLI filter flags (AND across dimensions, union within each)

      --prefix-file <PATH>
          Load a newline-delimited list of prefixes from a file Lines starting with # and blank lines are ignored

      --use-cache
          Use the default XDG cache directory ($XDG_CACHE_HOME/monocle) for MRT files. Overridden by --cache-dir if both are specified

      --cache-dir <CACHE_DIR>
          Override cache directory for downloaded MRT files. Files are stored as {cache-dir}/{collector}/{path}. If a file already exists in cache, it will be used instead of downloading

  -o, --origin-asn <ORIGIN_ASN>
          Filter by origin AS Number(s), comma-separated. Prefix with ! to exclude

  -p, --prefix <PREFIX>
          Filter by network prefix(es), comma-separated. Prefix with ! to exclude

  -s, --include-super
          Include super-prefixes when filtering

  -S, --include-sub
          Include sub-prefixes when filtering

  -j, --peer-ip <PEER_IP>
          Filter by peer IP address(es)

  -J, --peer-asn <PEER_ASN>
          Filter by peer ASN(s), comma-separated. Prefix with ! to exclude

  -C, --community <COMMUNITIES>
          Filter by BGP community value(s), comma-separated (`A:B` or `A:B:C`). Each part can be a number or `*` wildcard (e.g., `*:100`, `13335:*`, `57866:104:31`). Prefix with ! to exclude
          
          [alias: --communities]

  -m, --elem-type <ELEM_TYPE>
          Filter by elem type: announce (a) or withdraw (w)

          Possible values:
          - a: BGP announcement
          - w: BGP withdrawal

  -t, --start-ts <START_TS>
          Filter by start unix timestamp inclusive
          
          [alias: --ts-start]

  -T, --end-ts <END_TS>
          Filter by end unix timestamp inclusive
          
          [alias: --ts-end]

  -d, --duration <DURATION>
          Duration from the start-ts or end-ts, e.g. 1h

  -a, --as-path <AS_PATH>
          Filter by AS path regex string

      --filter <KEY=VALUE>
          Apply a bgpkit-parser filter expression (`key=value` or `key!=value`). May be specified multiple times. Time filter keys are rejected; use `--start-ts`, `--end-ts`, and `--duration` instead

      --only-to-customer <ONLY_TO_CUSTOMER>
          Filter by only-to-customer ASN (RFC 9234). Use `*`/`!*` for presence. Maps to the bgpkit-parser filter key `otc` internally
          
          [alias: --otc]

      --next-hop <NEXT_HOP>
          Filter by next-hop IP address. Use `*`/`!*` for presence

      --origin <ORIGIN>
          Filter by ORIGIN attribute: igp, egp, or incomplete. Use `*`/`!*` for presence

      --local-pref <LOCAL_PREF>
          Filter by LOCAL_PREF value. Use `*`/`!*` for presence
          
          [alias: --lp]

      --med <MED>
          Filter by MED value. Use `*`/`!*` for presence

      --atomic-aggregate <ATOMIC_AGGREGATE>
          Filter by atomic-aggregate flag: true or false
          
          [possible values: true, false]

      --aggr-asn <AGGR_ASN>
          Filter by aggregator ASN. Use `*`/`!*` for presence

      --aggr-ip <AGGR_IP>
          Filter by aggregator IP address. Use `*`/`!*` for presence

      --peer-bgp-id <PEER_BGP_ID>
          Filter by peer BGP identifier (router ID). Use `*`/`!*` for presence
          
          [alias: --peer-router-id]

  -c, --collector <COLLECTOR>
          Filter by collector, e.g., rrc00 or route-views2

  -P, --project <PROJECT>
          Filter by route collection project, i.e., riperis or routeviews

  -D, --dump-type <DUMP_TYPE>
          Specify data dump type to search (updates or RIB dump)

          Possible values:
          - updates:     BGP updates only
          - rib:         BGP RIB dump only
          - rib-updates: BGP RIB dump and BGP updates
          
          [default: updates]

      --concurrency <CONCURRENCY>
          Search concurrency (0 = auto/rayon default; overrides config)

      --remote-url <URL>
          Remote Monocle server URL (e.g., http://localhost:8080/api/v1/search/stream). When set, search runs against the remote server instead of locally

      --remote-token <TOKEN>
          Bearer token for remote server auth

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

#### Local Caching

Enable local caching with `--use-cache` (default XDG cache path) or `--cache-dir` (custom path):

```bash
# Cache MRT files under $XDG_CACHE_HOME/monocle
monocle search -t 2024-01-01 -d 1h -p 1.1.1.0/24 --use-cache

# Cache MRT files to a custom directory
monocle search -t 2024-01-01 -d 1h -p 8.8.8.0/24 --cache-dir /tmp/mrt-cache

# --cache-dir overrides --use-cache when both are specified
monocle search -t 2024-01-01 -d 1h -p 8.8.8.0/24 --use-cache --cache-dir /tmp/mrt-cache
```

Features:
- Files are cached as `{cache-dir}/{collector}/{path}` (e.g., `cache/rrc00/2024.01/updates.20240101.0000.gz`)
- Uses `.partial` extension during downloads to handle interrupted transfers
- **Broker query caching**: When caching is enabled (`--use-cache` or `--cache-dir`), broker API results are cached in SQLite at `{cache-dir}/broker-cache.sqlite3`
- Default cache path for `--use-cache` is `$XDG_CACHE_HOME/monocle` (fallback: `~/.cache/monocle`)
- Only queries with end time >2 hours in the past are cached (recent data may still change)
- Enables offline operation: run search once with network, then run same search again without network using cached results

Example: search for BGP announcements for a prefix during a specific time window:

```text
➜  monocle search -t 2024-01-01T00:00:00Z -T 2024-01-01T00:01:00Z \
    -c rrc00 -p 1.1.1.0/24 -m a
```

Use `--broker-files` to see the list of MRT files that would be queried without actually parsing them:

```text
➜  monocle search -t 2024-01-01T00:00:00Z -T 2024-01-01T01:00:00Z \
    -c rrc00 --broker-files
```

#### Remote Search

Use `--remote-url` to run search against a remote Monocle HTTP service instead
of locally. This is useful when the service is deployed with pre-loaded data or
when you want to offload parsing to a dedicated server.

```text
➜  monocle search -t 2024-01-01T00:00:00Z -T 2024-01-01T00:01:00Z \
    -c rrc00 \
    --remote-url http://monocle.example.net:8080/api/v1/search/stream
```

If the remote server has auth enabled, provide the token with `--remote-token`:

```text
➜  monocle search -t 2024-01-01T00:00:00Z -T 2024-01-01T00:01:00Z \
    -c rrc00 \
    --remote-url http://monocle.example.net:8080/api/v1/search/stream \
    --remote-token my-secret-token
```

Output is formatted using the same formatters as local search (`--format`, `--json`, etc.).

### `monocle watch`

Stream live BGP messages from [RIPE RIS Live](https://ris-live.ripe.net/) with the same filter semantics as `monocle parse`, and optionally record the filtered stream to an MRT updates file for offline replay.

```text
➜  monocle watch --help
Watch live BGP messages from RIPE RIS Live, with filter pushdown to the subscription and optional MRT recording for offline replay.

Live vantage is RIS collectors only, not global visibility. Watch requires --firehose for an unfiltered stream.

Usage: monocle watch [OPTIONS]

Options:
  -H, --host <HOST>
          RRC host to subscribe to (e.g. rrc00). All active RRCs if omitted

      --debug
          Print debug information

      --firehose
          Drink from the full unfiltered stream (~5k msgs/s). Required only when no filter is given at all; filters without a server-side scope (host/prefix/peer) still receive the full feed but are applied client-side

      --format <FORMAT>
          Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)

      --no-reconnect
          Disable automatic reconnection on abnormal disconnects

      --json
          Output as JSON objects (shortcut for --format json-pretty)

  -M, --record <PATH>
          Record the filtered stream to an MRT updates file for offline replay (e.g. `monocle parse out.mrt.bz2`)

      --no-update
          Disable automatic database updates (use existing cached data only)

      --pretty
          Pretty-print JSON output

  -f, --fields <FIELDS>
          Comma-separated list of fields to output

      --time-format <TIME_FORMAT>
          Timestamp output format (unix or rfc3339)

          Possible values:
          - unix:    Unix timestamp (integer or float) - default for backward compatibility
          - rfc3339: RFC3339/ISO 8601 format (e.g., "2023-10-11T15:00:00Z")
          
          [default: unix]

  -o, --origin-asn <ORIGIN_ASN>
          Filter by origin AS Number(s), comma-separated. Prefix with ! to exclude

  -p, --prefix <PREFIX>
          Filter by network prefix(es), comma-separated. Prefix with ! to exclude

  -s, --include-super
          Include super-prefixes when filtering

  -S, --include-sub
          Include sub-prefixes when filtering

  -j, --peer-ip <PEER_IP>
          Filter by peer IP address(es)

  -J, --peer-asn <PEER_ASN>
          Filter by peer ASN(s), comma-separated. Prefix with ! to exclude

  -C, --community <COMMUNITIES>
          Filter by BGP community value(s), comma-separated (`A:B` or `A:B:C`). Each part can be a number or `*` wildcard (e.g., `*:100`, `13335:*`, `57866:104:31`). Prefix with ! to exclude
          
          [alias: --communities]

  -m, --elem-type <ELEM_TYPE>
          Filter by elem type: announce (a) or withdraw (w)

          Possible values:
          - a: BGP announcement
          - w: BGP withdrawal

  -a, --as-path <AS_PATH>
          Filter by AS path regex string

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

Filters mirror `monocle parse`: `--origin-asn`, `--prefix` with `-s`/`-S`, `--peer-ip`, `--peer-asn`, `--community`, `--as-path`, `--elem-type`, plus `-f/--fields` and `--format`. Host, prefixes, peer IPs, and elem type are pushed down to the RIS Live subscription to reduce traffic; origin ASN, peer ASN, community, and AS-path predicates always run client-side with parser semantics (the RIS Live `path` pattern cannot express AS_SET origins, and every element predicate is re-checked locally because RIS selects whole UPDATE messages). Multi-value prefixes and peer IPs expand to one subscription per combination.

Examples:

```console
# Watch everything originated by Cloudflare
monocle watch --origin-asn 13335

# Scope to one collector and a prefix including sub-prefixes, and record the stream
monocle watch --host rrc00 --prefix 45.57.60.0/24 -S --record incident.mrt.bz2

# JSON output, filtered with jq
monocle watch --origin-asn 13335 --json | jq -c 'select(.prefix|contains("2400:cb00"))'
```

Recordings are MRT updates files (BGP4MP) and replay offline through the regular parse pipeline with the same filters:

```console
monocle parse incident.mrt.bz2 --origin-asn 2906
```

Notes:

- A completely unfiltered invocation requires `--firehose` (~5k msgs/s measured). Prefer `--host`, `--prefix`, or `--peer-ip` to cut bandwidth; those are applied server-side.
- Reconnects automatically with backoff on abnormal disconnects. Pass `--no-reconnect` to make stream errors fatal with a nonzero exit, e.g. in scripts.
- The live vantage is RIS Live collectors only, not global visibility.

### `monocle rib`

Reconstruct final RIB state at one or more arbitrary timestamps by loading the latest RIB at or before each requested `rib_ts` and replaying updates up to the exact timestamp.

```text
➜  monocle rib --help
Reconstruct final RIB state at one or more arbitrary timestamps

Usage: monocle rib [OPTIONS] <RIB_TS>...

Arguments:
  <RIB_TS>...  Target RIB timestamp operand. Repeat to request multiple snapshots

Options:
  -o, --origin-asn <ORIGIN_ASN>    Filter by origin AS Number(s), comma-separated. Prefix with ! to exclude
  -C, --country <COUNTRY>          Filter by origin ASN registration country
      --debug                      Print debug information
      --format <FORMAT>            Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
  -p, --prefix <PREFIX>            Filter by network prefix(es), comma-separated. Prefix with ! to exclude
      --json                       Output as JSON objects (shortcut for --format json-pretty)
  -s, --include-super              Include super-prefixes when filtering
      --no-update                  Disable automatic database updates (use existing cached data only)
  -S, --include-sub                Include sub-prefixes when filtering
  -J, --peer-asn <PEER_ASN>        Filter by peer ASN(s), comma-separated. Prefix with ! to exclude
  -a, --as-path <AS_PATH>          Filter by AS path regex string
  -c, --collector <COLLECTOR>      Filter by collector, e.g., rrc00 or route-views2
  -P, --project <PROJECT>          Filter by route collection project, i.e. riperis or routeviews
      --full-feed-only             Keep only full-feed peers based on broker peer metadata
      --sqlite-path <SQLITE_PATH>  SQLite output file path
  -h, --help                       Print help
  -V, --version                    Print version
```

Behavior:

- A single timestamp operand writes to stdout by default.
- Stdout output is the reconstructed final route set, not an MRT/table-dump export.
- Stdout follows the normal streaming formatter, so the default is `psv` unless `--format` or `--json` is provided.
- Repeated timestamp operands require `--sqlite-path` and are written to one merged SQLite file.
- Providing `--sqlite-path` writes the reconstructed results to that SQLite file instead of stdout.
- If any selected collector has no RIB at or before a requested `rib_ts`, the command aborts instead of producing a partial result.
- `--country` uses local ASInfo registration data, and `--full-feed-only` keeps only peers with at least 800k IPv4 prefixes or 100k IPv6 prefixes in broker peer metadata.

SQLite Output Schema:

When using `--sqlite-path`, the output contains two tables:

**`ribs` table** - Final reconstructed RIB states:
```sql
CREATE TABLE ribs (
    rib_ts INTEGER NOT NULL,         -- Target RIB timestamp (the time you requested)
    timestamp REAL NOT NULL,         -- Actual BGP message timestamp
    collector TEXT NOT NULL,         -- Route collector name (e.g., 'rrc00')
    peer_ip TEXT NOT NULL,           -- Peer IP address
    peer_asn INTEGER NOT NULL,       -- Peer AS number
    prefix TEXT NOT NULL,            -- Network prefix
    path_id INTEGER,                 -- BGP path identifier (for add-path)
    as_path TEXT,                    -- AS path string
    origin_asns TEXT                 -- Origin AS numbers (space-separated)
);
```
- Contains one row per (rib_ts, route) showing the final routing table state at each requested timestamp.
- Query example: `SELECT * FROM ribs WHERE rib_ts = 1704067200 AND prefix = '1.1.1.0/24';`

**`updates` table** - Filtered BGP updates (2nd and later RIBs only):
```sql
CREATE TABLE updates (
    rib_ts INTEGER NOT NULL,         -- Target RIB timestamp this update contributed to
    timestamp REAL NOT NULL,         -- When the update message was received
    collector TEXT NOT NULL,         -- Route collector name
    peer_ip TEXT NOT NULL,           -- Peer IP address
    peer_asn INTEGER NOT NULL,       -- Peer AS number
    prefix TEXT NOT NULL,            -- Network prefix
    path_id INTEGER,                 -- BGP path identifier
    as_path TEXT,                    -- AS path string
    origin_asns TEXT,               -- Origin AS numbers
    elem_type TEXT NOT NULL          -- 'ANNOUNCE' or 'WITHDRAW'
);
```
- Contains filtered updates that were applied to build 2nd and later RIB snapshots.
- **Not populated for the first/base RIB** (loaded directly from RIB dump file).
- Shows the incremental changes between consecutive RIB states.
- Useful for understanding what changed between snapshots.
- Query example: `SELECT * FROM updates WHERE rib_ts = 1704090000 ORDER BY timestamp;`

Examples:

```bash
# Print the reconstructed RIB for a single timestamp to stdout
monocle rib 2025-09-01T12:00:00Z -c rrc00 -o 13335

# Write multiple timestamps to one merged SQLite file in the current directory
monocle rib \
  2025-09-01T12:00:00Z \
  2025-09-01T18:00:00Z \
  --sqlite-path /tmp/rrc00-us.sqlite3 \
  -c rrc00 \
  --country US \
  --full-feed-only

# Write a single reconstructed snapshot to SQLite
monocle rib 2025-09-01T12:00:00Z --sqlite-path /tmp/route-views2.sqlite3 -c route-views2
```

### `monocle time`

Parse and convert time strings between various formats.

```text
➜  monocle time --help
Time conversion utilities

Usage: monocle time [OPTIONS] [TIME]...

Arguments:
  [TIME]...  Time stamp or time string to convert

Options:
  -s, --simple           Simple output, only print the converted time (RFC3339 format)
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

Examples:

```text
➜  monocle time 1704067200
┌────────────┬──────────────────────┬─────────────────────────────────────┐
│ unix       │ rfc3339              │ human                               │
├────────────┼──────────────────────┼─────────────────────────────────────┤
│ 1704067200 │ 2024-01-01T00:00:00Z │ Mon, Jan 1, 2024 at 12:00:00 AM UTC │
└────────────┴──────────────────────┴─────────────────────────────────────┘

➜  monocle time "2024-01-01T00:00:00Z"
┌────────────┬──────────────────────┬─────────────────────────────────────┐
│ unix       │ rfc3339              │ human                               │
├────────────┼──────────────────────┼─────────────────────────────────────┤
│ 1704067200 │ 2024-01-01T00:00:00Z │ Mon, Jan 1, 2024 at 12:00:00 AM UTC │
└────────────┴──────────────────────┴─────────────────────────────────────┘

➜  monocle time "yesterday" "last week"
```

### `monocle inspect`

Unified AS and prefix information lookup. Replaces the former `whois` and `pfx2as` commands.

By default, `inspect` shows all available information for ASN and prefix queries, including:
- **Basic**: AS name, country, organization, and PeeringDB info (website, IRR AS-SET)
- **Prefixes**: Announced prefixes with RPKI validation status
- **Connectivity**: AS relationships (upstreams, peers, downstreams)
- **RPKI**: ROAs and ASPA records

When querying multiple ASNs, a **glance table** is automatically shown first, providing a quick overview of all queried ASNs before the detailed per-ASN information.

```text
➜  monocle inspect --help
Unified AS and prefix information lookup

Usage: monocle inspect [OPTIONS] [QUERY]...

Arguments:
  [QUERY]...  One or more queries: ASN (13335, AS13335), prefix (1.1.1.0/24), IP (1.1.1.1), or name (cloudflare)

Options:
  -a, --asn                Force treat queries as ASNs
      --debug              Print debug information
  -p, --prefix             Force treat queries as prefixes
      --format <FORMAT>    Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
  -n, --name               Force treat queries as name search
  -c, --country <COUNTRY>  Search by country code (e.g., US, DE)
      --json               Output as JSON objects (shortcut for --format json-pretty)
      --no-update          Disable automatic database updates (use existing cached data only)
      --show <SECTION>     Select data sections to display (can be repeated). Overrides defaults. Available: basic, prefixes, connectivity, rpki, all
      --full               Show all data sections with no limits
      --full-roas          Show all RPKI ROAs (default: top 10)
      --full-prefixes      Show all prefixes (default: top 10)
      --full-connectivity  Show all neighbors (default: top 5 per category)
      --limit <N>          Limit search results (default: 20)
  -u, --update             Force refresh the asinfo database
  -h, --help               Print help
  -V, --version            Print version
```

Examples:

```text
# Look up AS by number (shows all information by default)
➜  monocle inspect 13335
Query: 13335 (type: asn)
─── Basic Information ───
ASN:     AS13335
Name:    CLOUDFLARENET
Country: US
Org:     Cloudflare, Inc.
Org ID:  CLOUD14-ARIN
Website: https://www.cloudflare.com
AS-SET:     AS13335:AS-CLOUDFLARE

─── Announced Prefixes ───
Total: 5526 (2409 IPv4, 3117 IPv6)
RPKI Validation: valid 5071 (91.8%), invalid 1 (0.0%), unknown 454 (8.2%)
╭─────────────────────┬────────────╮
│ Prefix              │ Validation │
├─────────────────────┼────────────┤
│ 103.186.74.0/24     │ unknown    │
│ ...                 │ ...        │
╰─────────────────────┴────────────╯
(showing 10 of 5526 prefixes, use --full-prefixes to show all)

─── Connectivity ───
...
(results truncated, use --full-connectivity to show all)

─── RPKI ───
ROAs: 4420 total (2754 IPv4, 1666 IPv6)
...
(ROA list truncated, use --full-roas to show all)

# Query multiple ASNs (glance table shown first)
➜  monocle inspect 13335 15169
─── Glance ───
╭─────────┬───────────────┬─────────┬──────────────────╮
│ ASN     │ Name          │ Country │ Org              │
├─────────┼───────────────┼─────────┼──────────────────┤
│ AS13335 │ CLOUDFLARENET │ US      │ Cloudflare, Inc. │
│ AS15169 │ GOOGLE        │ US      │ Google LLC       │
╰─────────┴───────────────┴─────────┴──────────────────╯

════════════════════════════════════════════════════════════════════════════════

Query: 13335 (type: asn)
─── Basic Information ───
...

# Search by name
➜  monocle inspect -n cloudflare
Query: cloudflare (type: name)

─── Search Results ───
Found: 5 matches
╭────────┬────────────────────────────┬─────────╮
│ ASN    │ Name                       │ Country │
├────────┼────────────────────────────┼─────────┤
│ 13335  │ CLOUDFLARENET              │ US      │
│ ...    │ ...                        │ ...     │
╰────────┴────────────────────────────┴─────────╯

# Look up prefix
➜  monocle inspect 1.1.1.0/24
Query: 1.1.1.0/24 (type: prefix)

─── Announced Prefix ───
╭────────────────┬────────────┬─────────┬────────────╮
│ Matched Prefix │ Match Type │ ASN     │ Validation │
├────────────────┼────────────┼─────────┼────────────┤
│ 1.1.1.0/24     │ exact      │ AS13335 │ valid      │
╰────────────────┴────────────┴─────────┴────────────╯

─── Covering ROAs ───
╭────────────┬────────────┬────────────┬───────╮
│ Prefix     │ Max Length │ Origin ASN │ TA    │
├────────────┼────────────┼────────────┼───────┤
│ 1.1.1.0/24 │ 24         │ AS13335    │ APNIC │
╰────────────┴────────────┴────────────┴───────╯

# Show only basic information
➜  monocle inspect 13335 --show basic
```

### `monocle country`

Look up country names and codes.

```text
➜  monocle country --help
Country name and code lookup utilities

Usage: monocle country [OPTIONS] [QUERY]

Arguments:
  [QUERY]  Search query: country code (e.g., "US") or partial name (e.g., "united")

Options:
  -a, --all              List all countries
      --debug            Print debug information
  -s, --simple           Output as simple text (code: name)
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

Examples:

```text
➜  monocle country US
┌──────┬───────────────┐
│ code │ name          │
├──────┼───────────────┤
│ US   │ United States │
└──────┴───────────────┘

➜  monocle country germany
┌──────┬─────────┐
│ code │ name    │
├──────┼─────────┤
│ DE   │ Germany │
└──────┴─────────┘
```

### `monocle as2rel`

Look up AS-level relationships between ASNs using BGPKIT's AS relationship data.

```text
➜  monocle as2rel --help
AS-level relationship lookup between ASNs

Usage: monocle as2rel [OPTIONS] <ASNS>...

Arguments:
  <ASNS>...
          One or more ASNs to query relationships for
          
          - Single ASN: shows all relationships for that ASN - Two ASNs: shows the relationship between them - Multiple ASNs: shows relationships for all pairs (asn1 < asn2)

Options:
  -u, --update
          Force update the local as2rel database

      --debug
          Print debug information

      --update-with <UPDATE_WITH>
          Update with a custom data file (local path or URL)

      --format <FORMAT>
          Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)

      --no-explain
          Hide the explanation text

      --json
          Output as JSON objects (shortcut for --format json-pretty)

      --sort-by-asn
          Sort by ASN2 ascending instead of connected percentage descending

      --no-update
          Disable automatic database updates (use existing cached data only)

      --show-name
          Show organization name for ASN2 (from asinfo database)

      --show-full-name
          Show full organization name without truncation (default truncates to 20 chars)

      --min-visibility <PERCENT>
          Minimum visibility percentage (0-100) to include in results
          
          Filters out relationships seen by fewer than this percentage of peers.

      --single-homed
          Only show ASNs that are single-homed to the queried ASN
          
          An ASN is single-homed if it has exactly one upstream provider. This finds ASNs where the queried ASN is their ONLY upstream.
          
          Only applicable when querying a single ASN.

      --is-upstream
          Only show relationships where the queried ASN is an upstream (provider)
          
          Shows the downstream customers of the queried ASN. Only applicable when querying a single ASN.

      --is-downstream
          Only show relationships where the queried ASN is a downstream (customer)
          
          Shows the upstream providers of the queried ASN. Only applicable when querying a single ASN.

      --is-peer
          Only show peer relationships
          
          Only applicable when querying a single ASN.

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

Output columns:
- `asn1` / `asn2`: The two ASNs being compared
- `connected`: Percentage of peers that see any connection between the ASNs
- `peer`: Percentage seeing pure peering relationship
- `as1_upstream`: Percentage seeing ASN1 as upstream of ASN2
- `as2_upstream`: Percentage seeing ASN2 as upstream of ASN1

Examples:

```text
# Look up relationship between two ASNs
➜  monocle as2rel 13335 174
┌───────┬──────┬───────────┬───────┬─────────────┬─────────────┐
│ asn1  │ asn2 │ connected │ peer  │ as1_upstream│ as2_upstream│
├───────┼──────┼───────────┼───────┼─────────────┼─────────────┤
│ 13335 │ 174  │ 95.2%     │ 85.1% │ 2.3%        │ 7.8%        │
└───────┴──────┴───────────┴───────┴─────────────┴─────────────┘

# Show all relationships for an ASN with names
➜  monocle as2rel 13335 --show-name | head -10

# Find ASNs that are single-homed to AS2914 (NTT)
➜  monocle as2rel 2914 --single-homed --show-name

# Find single-homed ASNs with at least 10% visibility
➜  monocle as2rel 2914 --single-homed --min-visibility 10

# Show only downstream customers of an ASN
➜  monocle as2rel 2914 --is-upstream --show-name

# Show only upstream providers of an ASN
➜  monocle as2rel 13335 --is-downstream --show-name

# Show relationships among multiple ASNs (all pairs)
➜  monocle as2rel 174 2914 3356 --show-name
```

### `monocle pfx2as`

Look up prefix-to-ASN mappings. Query by prefix to find origin ASNs, or by ASN to find announced prefixes.
Results include RPKI validation status for each prefix-ASN pair.

```text
➜  monocle pfx2as --help
Prefix-to-ASN mapping lookup

Query by prefix to find origin ASNs, or by ASN to find announced prefixes. Includes RPKI validation status for each prefix-ASN pair.

Usage: monocle pfx2as [OPTIONS] <QUERY>

Arguments:
  <QUERY>
          Query: an IP prefix (e.g., 1.1.1.0/24) or ASN (e.g., 13335, AS13335)

Options:
  -u, --update
          Force update the local pfx2as database

      --debug
          Print debug information

      --include-sub
          Include sub-prefixes (more specific) in results when querying by prefix

      --format <FORMAT>
          Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)

      --include-super
          Include super-prefixes (less specific) in results when querying by prefix

      --json
          Output as JSON objects (shortcut for --format json-pretty)

      --show-name
          Show AS name for each origin ASN

      --no-update
          Disable automatic database updates (use existing cached data only)

      --show-full-name
          Show full AS name without truncation (default truncates to 20 chars)

  -l, --limit <N>
          Limit the number of results (default: no limit)

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

Examples:

```text
# Look up a prefix - shows origin ASN and RPKI validation status
➜  monocle pfx2as 1.1.1.0/24
╭────────────┬────────────┬───────╮
│ prefix     │ origin_asn │ rpki  │
├────────────┼────────────┼───────┤
│ 1.1.1.0/24 │ 13335      │ valid │
╰────────────┴────────────┴───────╯

# Look up with AS name
➜  monocle pfx2as 1.1.1.0/24 --show-name
╭────────────┬────────────┬───────────────┬───────╮
│ prefix     │ origin_asn │ as_name       │ rpki  │
├────────────┼────────────┼───────────────┼───────┤
│ 1.1.1.0/24 │ 13335      │ CLOUDFLARENET │ valid │
╰────────────┴────────────┴───────────────┴───────╯

# Look up by ASN - shows all prefixes announced by the ASN
➜  monocle pfx2as 13335 --limit 5 --show-name
╭─────────────────────┬────────────┬───────────────┬───────────╮
│ prefix              │ origin_asn │ as_name       │ rpki      │
├─────────────────────┼────────────┼───────────────┼───────────┤
│ 172.69.7.0/24       │ 13335      │ CLOUDFLARENET │ valid     │
│ 2606:4700:839a::/48 │ 13335      │ CLOUDFLARENET │ valid     │
│ 8.36.218.0/24       │ 13335      │ CLOUDFLARENET │ not_found │
│ 2400:cb00:b8e6::/48 │ 13335      │ CLOUDFLARENET │ valid     │
│ 172.68.134.0/24     │ 13335      │ CLOUDFLARENET │ valid     │
╰─────────────────────┴────────────┴───────────────┴───────────╯

# Include sub-prefixes (more specific prefixes)
➜  monocle pfx2as 8.8.0.0/16 --include-sub --limit 5 --show-name
╭──────────────┬────────────┬────────────┬───────────╮
│ prefix       │ origin_asn │ as_name    │ rpki      │
├──────────────┼────────────┼────────────┼───────────┤
│ 8.0.0.0/12   │ 3356       │ LEVEL3     │ not_found │
│ 8.8.8.0/24   │ 15169      │ GOOGLE     │ valid     │
│ 8.8.249.0/24 │ 989        │ ANAXA3-ASN │ valid     │
│ 8.8.216.0/24 │ 13781      │ ENERGYNET  │ valid     │
│ 8.8.64.0/24  │ 3356       │ LEVEL3     │ not_found │
╰──────────────┴────────────┴────────────┴───────────╯

# Include super-prefixes (less specific prefixes)
➜  monocle pfx2as 1.1.1.0/24 --include-super

# JSON output
➜  monocle pfx2as 13335 --limit 3 --json
[
  {
    "prefix": "172.69.7.0/24",
    "origin_asn": 13335,
    "rpki": "valid"
  },
  {
    "prefix": "2606:4700:839a::/48",
    "origin_asn": 13335,
    "rpki": "valid"
  },
  {
    "prefix": "8.36.218.0/24",
    "origin_asn": 13335,
    "rpki": "not_found"
  }
]
```

### `monocle rpki`

RPKI utilities for validation and listing ROAs/ASPAs.

Data sources:
- Current data: [Cloudflare's rpki.json](https://rpki.cloudflare.com/rpki.json) (cached locally in SQLite)
- Historical data: [RIPE NCC RPKI archives](https://ftp.ripe.net/rpki/) and [RPKIviews](https://rpkiviews.org/)

```text
➜  monocle rpki --help
RPKI utilities

Usage: monocle rpki [OPTIONS] <COMMAND>

Commands:
  validate  validate a prefix-asn pair using cached RPKI data
  roas      list ROAs from RPKI data (current or historical via bgpkit-commons)
  aspas     list ASPAs from RPKI data (current or historical via bgpkit-commons)
  help      Print this message or the help of the given subcommand(s)

Options:
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

#### `monocle rpki validate`

Validate a prefix-ASN pair against cached RPKI data. Implements RFC 6811 validation logic:
- **Valid**: Covering ROA exists with matching ASN and prefix length ≤ max_length
- **Invalid**: Covering ROA exists but ASN doesn't match or prefix length exceeds max_length
- **NotFound**: No covering ROA exists for the prefix

```text
➜  monocle rpki validate --help
validate a prefix-asn pair using cached RPKI data

Usage: monocle rpki validate [OPTIONS] [RESOURCES] [RESOURCES]...

Arguments:
  [RESOURCES] [RESOURCES]...  Two resources: one prefix and one ASN (order does not matter)

Options:
  -r, --refresh          Force refresh the RPKI cache before validation
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

Examples:

```text
➜  monocle rpki validate 1.1.1.0/24 13335
┌────────────┬───────┬────────┬───────────────────────────────────┐
│ prefix     │ asn   │ status │ reason                            │
├────────────┼───────┼────────┼───────────────────────────────────┤
│ 1.1.1.0/24 │ 13335 │ Valid  │ Covered by ROA: 1.1.1.0/24-24     │
└────────────┴───────┴────────┴───────────────────────────────────┘

➜  monocle rpki validate 1.1.1.0/24 12345
┌────────────┬───────┬─────────┬────────────────────────────────────────────┐
│ prefix     │ asn   │ status  │ reason                                     │
├────────────┼───────┼─────────┼────────────────────────────────────────────┤
│ 1.1.1.0/24 │ 12345 │ Invalid │ ASN mismatch: ROA allows 13335, got 12345  │
└────────────┴───────┴─────────┴────────────────────────────────────────────┘
```

#### `monocle rpki roas`

List ROAs from RPKI data. Supports both current (cached from Cloudflare) and historical data.

```text
➜  monocle rpki roas --help
list ROAs from RPKI data (current or historical via bgpkit-commons)

Usage: monocle rpki roas [OPTIONS] [RESOURCES]...

Arguments:
  [RESOURCES]...  Filter by resources (prefixes or ASNs, auto-detected)

Options:
      --date <DATE>            Load historical data for this date (YYYY-MM-DD)
      --debug                  Print debug information
      --source <SOURCE>        Historical data source: ripe, rpkiviews (default: ripe) [default: ripe]
      --collector <COLLECTOR>  RPKIviews collector: sobornost, massars, attn, kerfuffle (default: sobornost) [default: sobornost]
      --format <FORMAT>        Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json                   Output as JSON objects (shortcut for --format json-pretty)
  -r, --refresh                Force refresh the RPKI cache (only applies to current data)
      --no-update              Disable automatic database updates (use existing cached data only)
  -h, --help                   Print help
  -V, --version                Print version
```

Examples:

```text
# List ROAs for an ASN (current data)
➜  monocle rpki roas 13335
┌───────┬─────────────────────┬────────────┐
│ asn   │ prefix              │ max_length │
├───────┼─────────────────────┼────────────┤
│ 13335 │ 1.0.0.0/24          │ 24         │
│ 13335 │ 1.1.1.0/24          │ 24         │
│ ...   │ ...                 │ ...        │
└───────┴─────────────────────┴────────────┘

# List ROAs for a prefix
➜  monocle rpki roas 1.1.1.0/24
┌───────┬────────────┬────────────┐
│ asn   │ prefix     │ max_length │
├───────┼────────────┼────────────┤
│ 13335 │ 1.1.1.0/24 │ 24         │
└───────┴────────────┴────────────┘

# Historical data from a specific date
➜  monocle rpki roas 13335 --date 2024-01-01 --source ripe
```

#### `monocle rpki aspas`

List ASPAs (Autonomous System Provider Authorizations) from RPKI data.

```text
➜  monocle rpki aspas --help
list ASPAs from RPKI data (current or historical via bgpkit-commons)

Usage: monocle rpki aspas [OPTIONS]

Options:
      --customer <CUSTOMER>    Filter by customer ASN
      --debug                  Print debug information
      --provider <PROVIDER>    Filter by provider ASN
      --date <DATE>            Load historical data for this date (YYYY-MM-DD)
      --format <FORMAT>        Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json                   Output as JSON objects (shortcut for --format json-pretty)
      --source <SOURCE>        Historical data source: ripe, rpkiviews (default: ripe) [default: ripe]
      --collector <COLLECTOR>  RPKIviews collector: sobornost, massars, attn, kerfuffle (default: sobornost) [default: sobornost]
      --no-update              Disable automatic database updates (use existing cached data only)
  -r, --refresh                Force refresh the RPKI cache (only applies to current data)
  -h, --help                   Print help
  -V, --version                Print version
```

Examples:

```text
# List all ASPAs
➜  monocle rpki aspas | head -10

# Filter by customer ASN
➜  monocle rpki aspas --customer 13335

# Filter by provider ASN
➜  monocle rpki aspas --provider 174
```

### `monocle ip`

Look up information about IP addresses.

```text
➜  monocle ip --help
IP information lookup

Usage: monocle ip [OPTIONS] [IP]

Arguments:
  [IP]  IP address to look up (optional)

Options:
      --simple           Print IP address only (e.g., for getting the public IP address quickly)
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

Examples:

```text
# Look up a specific IP
➜  monocle ip 1.1.1.1
┌─────────────┬─────────────────────────────────────────────────┐
│ Field       │ Value                                           │
├─────────────┼─────────────────────────────────────────────────┤
│ ip          │ 1.1.1.1                                         │
│ asn         │ 13335                                           │
│ as_name     │ CLOUDFLARENET                                   │
│ country     │ AU                                              │
│ ...         │ ...                                             │
└─────────────┴─────────────────────────────────────────────────┘

# Get your public IP info
➜  monocle ip
```

### `monocle config`

Show monocle configuration, data paths, and manage the database.

```text
➜  monocle config --help
Show monocle configuration, data paths, and database management

Usage: monocle config [OPTIONS] [COMMAND]

Commands:
  update   Update data source(s)
  backup   Backup the database to a destination
  sources  List available data sources and their status
  help     Print this message or the help of the given subcommand(s)

Options:
      --debug            Print debug information
      --format <FORMAT>  Output format: table, markdown, json, json-pretty, json-line, psv (default varies by command)
      --json             Output as JSON objects (shortcut for --format json-pretty)
  -v, --verbose          Show detailed information about all data files
      --no-update        Disable automatic database updates (use existing cached data only)
  -h, --help             Print help
  -V, --version          Print version
```

Examples:

```text
# Show configuration and database status
➜  monocle config
Configuration:
  Config file: ~/.config/monocle/monocle.toml
  Data directory: ~/.local/share/monocle
  Cache directory: ~/.cache/monocle

SQLite Database: ~/.local/share/monocle/monocle-data.sqlite3
  Size: 45.2 MB
  ASInfo: 120415 ASes
  AS2Rel: 1234567 relationships
  RPKI: 784188 ROAs, 388 ASPAs (updated 2 hours ago)
  Pfx2as: 1000000 prefixes

# Update all data sources
➜  monocle config update

# Update a specific source
➜  monocle config update --asinfo
➜  monocle config update --rpki

# Backup the database
➜  monocle config backup ~/monocle-backup.sqlite3

# List available data sources
➜  monocle config sources
```

Notes:
- Persistent data is stored in a single SQLite file at `{data-dir}/monocle-data.sqlite3`
- The default cache directory (`$XDG_CACHE_HOME/monocle`) is created and used on demand when running `monocle search --use-cache`

### `monocle server`

Start the Monocle HTTP/SSE service for programmatic access via REST and
Server-Sent Events.

```text
➜  monocle server --help
Start the Monocle HTTP service (REST: /api/v1, search stream: /api/v1/search/stream)

Usage: monocle server [OPTIONS]

Options:
      --address <ADDRESS>
          Address to bind to (overrides config server_address)

      --port <PORT>
          Port to listen on (overrides config server_port)

      --max-search-batch-size <MAX_SEARCH_BATCH_SIZE>
          Maximum number of elements per SSE batch (overrides config)

      --max-search-results <MAX_SEARCH_RESULTS>
          Maximum search results per request (0 = unlimited, overrides config)

      --search-timeout-secs <SEARCH_TIMEOUT_SECS>
          Search timeout in seconds (0 = no timeout, overrides config)

      --auth-enabled <AUTH_ENABLED>
          Enable token auth for /api/v1/* endpoints (overrides config)

      --auth-token <AUTH_TOKEN>
          Bearer token for auth (overrides config)

      --debug
          Print debug information

      --config <CONFIG>
          Path to monocle.toml config file

  -h, --help
          Print help
```

**Endpoints:**

| Method | Path | Description |
|--------|------|-------------|
| GET | `/health` | Health check (always open) |
| GET | `/api/v1/system/info` | Server metadata and endpoint list |
| POST | `/api/v1/search/stream` | SSE streaming BGP search |
| POST | `/api/v1/time/parse` | Parse time strings |
| POST | `/api/v1/country/lookup` | Country code/name lookup |
| POST | `/api/v1/ip/lookup` | IP geolocation lookup |
| GET | `/api/v1/ip/public` | Caller's public IP info |
| GET | `/api/v1/database/status` | Database state (no side effects) |
| POST | `/api/v1/database/refresh` | Refresh a data source |
| GET | `/api/v1/rpki/roa/lookup` | List ROAs from cache |
| GET | `/api/v1/rpki/aspa/lookup` | List ASPAs from cache |
| POST | `/api/v1/rpki/roa/validate` | Validate prefix+ASN against ROAs |
| GET | `/api/v1/pfx2as/lookup` | Prefix-to-ASN mapping lookup |
| GET | `/api/v1/as2rel/relationship` | AS relationship between two ASNs |
| POST | `/api/v1/as2rel/search` | Search AS relationships |
| POST | `/api/v1/as2rel/refresh` | Refresh AS2REL data |
| POST | `/api/v1/inspect/query` | Unified AS/prefix/country lookup |
| POST | `/api/v1/inspect/refresh` | Refresh all inspect data sources |

For detailed API specification, see [`src/server/README.md`](src/server/README.md).

Example:

```text
➜  monocle server
Starting HTTP server on 127.0.0.1:8080 (auth: false)

➜  monocle server --address 0.0.0.0 --port 3000
Starting HTTP server on 0.0.0.0:3000 (auth: false)

➜  monocle server --auth-enabled true --auth-token my-secret
Starting HTTP server on 127.0.0.1:8080 (auth: true)
```

Search via SSE:

```bash
curl -N -H 'Accept: text/event-stream' \
  -H 'Content-Type: application/json' \
  -d '{"filters":{"start_ts":"2024-01-01T00:00:00Z","end_ts":"2024-01-01T00:01:00Z","collector":"rrc00","project":"riperis","dump_type":"updates"},"batch_size":100}' \
  http://127.0.0.1:8080/api/v1/search/stream
```

Deploy with Docker:

```bash
docker compose up -d
curl http://localhost:8080/health
```
