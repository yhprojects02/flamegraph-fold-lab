pub struct ProfilePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub filename: &'static str,
    pub baseline_filename: &'static str,
    pub format_hint: &'static str,
    pub content: &'static str,
    pub baseline_content: &'static str,
}

pub fn all_presets() -> Vec<ProfilePreset> {
    vec![
        ProfilePreset {
            id: "rust-alloc-thrash",
            name: "Rust Tokio + Serde Alloc Thrash",
            subtitle: "Folded stacks (.folded) showing JSON cloning & jemalloc contention",
            filename: "order-gateway-prod.folded",
            baseline_filename: "",
            format_hint: "Folded Stacks",
            content: PRESET_RUST_ALLOC,
            baseline_content: "",
        },
        ProfilePreset {
            id: "linux-perf-mutex",
            name: "Linux perf script Lock Contention",
            subtitle: "Raw multi-line `perf script` trace with futex stalls & kernel syscalls",
            filename: "ledger-worker.perf.txt",
            baseline_filename: "",
            format_hint: "Linux perf script",
            content: PRESET_PERF_SCRIPT,
            baseline_content: "",
        },
        ProfilePreset {
            id: "checkout-regression-diff",
            name: "Checkout v2.4 vs v2.3 Regression Diff",
            subtitle: "Dual-profile differential flame graph catching regex & TLS CPU spike",
            filename: "checkout-v2.4-candidate.folded",
            baseline_filename: "checkout-v2.3-baseline.folded",
            format_hint: "Diff Mode (.folded)",
            content: PRESET_DIFF_CANDIDATE,
            baseline_content: PRESET_DIFF_BASELINE,
        },
    ]
}

const PRESET_RUST_ALLOC: &str = r#"order_gateway::main;tokio::runtime::park;epoll_wait 42
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;serde_json::de::from_slice;serde_json::read::parse_str;alloc::alloc::alloc;__rdl_alloc 215
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;serde_json::de::from_slice;alloc::raw_vec::grow_amortized;malloc 164
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;order_gateway::pricing::evaluate_rules;regex::re_unicode::Regex::new;regex_syntax::hir::translate 188
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;order_gateway::pricing::evaluate_rules;order_gateway::pricing::apply_discount_tiers 76
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;serde_json::ser::to_vec;alloc::vec::Vec::reserve;realloc 118
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;sqlx::pool::Pool::acquire;parking_lot::raw_mutex::lock_slow;futex_wait 94
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_quote;sqlx::postgres::connection::execute;std::sys::unix::net::Socket::read;sys_read 68
order_gateway::main;tokio::runtime::worker;hyper::server::conn::poll;order_gateway::http::handle_health;hyper::body::Body::from 14
order_gateway::main;tokio::runtime::worker;order_gateway::metrics::flush_prometheus;std::io::Write::write_all;sys_write 31
"#;

const PRESET_PERF_SCRIPT: &str = r#"ledger-worker 18422 [002] 41205.110231:   1000000 cpu-clock:
        ffffffff9a120410 futex_wait_queue ([kernel.kallsyms])
        ffffffff9a121190 do_futex ([kernel.kallsyms])
        7f8a1204b210 pthread_mutex_lock+0x48 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a10248a0 ledger::cache::ShardMap::get+0x34 (/usr/local/bin/ledger-worker)
        55b8a1019c10 ledger::engine::post_journal_entry+0x112 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18422 [002] 41205.111231:   1000000 cpu-clock:
        ffffffff9a120410 futex_wait_queue ([kernel.kallsyms])
        ffffffff9a121190 do_futex ([kernel.kallsyms])
        7f8a1204b210 pthread_mutex_lock+0x48 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a10248a0 ledger::cache::ShardMap::get+0x34 (/usr/local/bin/ledger-worker)
        55b8a1019c10 ledger::engine::post_journal_entry+0x112 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18423 [003] 41205.112231:   1000000 cpu-clock:
        ffffffff9a120410 futex_wait_queue ([kernel.kallsyms])
        ffffffff9a121190 do_futex ([kernel.kallsyms])
        7f8a1204b210 pthread_mutex_lock+0x48 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a10248a0 ledger::cache::ShardMap::get+0x34 (/usr/local/bin/ledger-worker)
        55b8a1019c10 ledger::engine::post_journal_entry+0x112 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18424 [001] 41205.113231:   1000000 cpu-clock:
        ffffffff9a341008 ext4_sync_file ([kernel.kallsyms])
        ffffffff9a29b400 vfs_fsync_range ([kernel.kallsyms])
        7f8a1209e100 fsync+0x14 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a1031120 ledger::wal::SegmentWriter::flush+0x7a (/usr/local/bin/ledger-worker)
        55b8a1019d90 ledger::engine::post_journal_entry+0x292 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18424 [001] 41205.114231:   1000000 cpu-clock:
        ffffffff9a341008 ext4_sync_file ([kernel.kallsyms])
        ffffffff9a29b400 vfs_fsync_range ([kernel.kallsyms])
        7f8a1209e100 fsync+0x14 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a1031120 ledger::wal::SegmentWriter::flush+0x7a (/usr/local/bin/ledger-worker)
        55b8a1019d90 ledger::engine::post_journal_entry+0x292 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18425 [000] 41205.115231:   1000000 cpu-clock:
        55b8a1040210 ledger::crypto::sha256_compress+0x90 (/usr/local/bin/ledger-worker)
        55b8a1031010 ledger::wal::SegmentWriter::append+0x42 (/usr/local/bin/ledger-worker)
        55b8a1019c88 ledger::engine::post_journal_entry+0x18a (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18425 [000] 41205.116231:   1000000 cpu-clock:
        7f8a12077100 __GI___libc_malloc+0x60 (/lib/x86_64-linux-gnu/libc.so.6)
        55b8a1028810 serde_json::ser::to_string+0x22 (/usr/local/bin/ledger-worker)
        55b8a101a020 ledger::audit::emit_event+0x44 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)

ledger-worker 18425 [000] 41205.117231:   1000000 cpu-clock:
        55b8a1019b10 ledger::engine::validate_balance+0x30 (/usr/local/bin/ledger-worker)
        55b8a1019c10 ledger::engine::post_journal_entry+0x112 (/usr/local/bin/ledger-worker)
        55b8a1004200 ledger::worker::run_loop+0x5c (/usr/local/bin/ledger-worker)
"#;

const PRESET_DIFF_BASELINE: &str = r#"checkout::serve;http::route;checkout::cart::price_items;checkout::tax::compute_sst 140
checkout::serve;http::route;checkout::cart::price_items;serde_json::de::from_slice;alloc::alloc 110
checkout::serve;http::route;checkout::promo::match_coupon;checkout::promo::lookup_table 65
checkout::serve;http::route;checkout::payment::authorize;rustls::conn::read_tls;sys_read 125
checkout::serve;http::route;checkout::payment::authorize;sqlx::query::execute;sys_write 105
checkout::serve;http::route;checkout::inventory::reserve;parking_lot::mutex::lock 55
"#;

const PRESET_DIFF_CANDIDATE: &str = r#"checkout::serve;http::route;checkout::cart::price_items;checkout::tax::compute_sst 135
checkout::serve;http::route;checkout::cart::price_items;serde_json::de::from_slice;alloc::alloc 92
checkout::serve;http::route;checkout::promo::match_coupon;regex::Regex::new;regex_automata::dfa::build 260
checkout::serve;http::route;checkout::payment::authorize;rustls::conn::read_tls;openssl::ssl::handshake;sys_read 195
checkout::serve;http::route;checkout::payment::authorize;sqlx::query::execute;sys_write 98
checkout::serve;http::route;checkout::inventory::reserve;parking_lot::mutex::lock 48
"#;
