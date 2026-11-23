//! The memory log's line budget (`memory_log.rs`, `METAL2VULKAN_LOG_MEMORY_LINES`): the count, the
//! closing line written once and nothing after it, the no-limit case, and the log through the
//! process's own budget, in a child process (the switches are read once per process).
//!
//! No device is needed: a log with no sink writes its lines on stderr.

use crate::memory_log::{closing_line, Budget, MemoryLog, Turn};

/// The marker that makes a run of [`the_process_log_ends_after_its_budget`] the child.
const CHILD: &str = "M2V_MEMORY_LOG_BUDGET_CHILD";

/// The name of the child test, as `--exact` takes it.
const CHILD_TEST: &str = "tests::memory_log_budget::the_process_log_ends_after_its_budget";

#[test]
fn a_budget_delivers_its_lines_then_one_closing_line_then_nothing() {
    let budget = Budget::new(Some(3));
    for _ in 0..3 {
        assert!(!budget.ended());
        assert_eq!(budget.turn(), Turn::Deliver);
    }
    // The closing line is asked for once; the log is over from then on.
    assert!(!budget.ended());
    assert_eq!(budget.turn(), Turn::Close(3));
    assert!(budget.ended());
    for _ in 0..100 {
        assert_eq!(budget.turn(), Turn::Ended);
        assert!(budget.ended());
    }
}

#[test]
fn a_budget_of_one_line_is_one_line_and_the_closing_line() {
    let budget = Budget::new(Some(1));
    assert_eq!(budget.turn(), Turn::Deliver);
    assert_eq!(budget.turn(), Turn::Close(1));
    assert_eq!(budget.turn(), Turn::Ended);
}

#[test]
fn no_limit_delivers_every_line_and_never_ends() {
    let budget = Budget::new(None);
    for _ in 0..10_000 {
        assert_eq!(budget.turn(), Turn::Deliver);
        assert!(!budget.ended());
    }
}

/// Threads asking together get distinct turns: exactly the budget's lines, one closing line, and
/// the rest ended.
#[test]
fn threads_asking_together_get_the_budget_once() {
    const LIMIT: u64 = 1000;
    let budget = Budget::new(Some(LIMIT));
    let turns: Vec<Turn> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| (0..500).map(|_| budget.turn()).collect::<Vec<_>>()))
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    let count = |wanted: Turn| turns.iter().filter(|&turn| *turn == wanted).count();
    assert_eq!(turns.len(), 4000);
    assert_eq!(count(Turn::Deliver), LIMIT as usize);
    assert_eq!(count(Turn::Close(LIMIT)), 1);
    assert_eq!(count(Turn::Ended), 4000 - LIMIT as usize - 1);
}

#[test]
fn the_closing_line_names_the_lines_and_the_variable() {
    assert_eq!(
        closing_line(50_000),
        "metal2vulkan: memory: the log ends here after 50000 lines (METAL2VULKAN_LOG_MEMORY_LINES)"
    );
}

/// With `METAL2VULKAN_LOG_MEMORY_LINES=5`, ten lines asked of the real log write five, the closing
/// line once, and nothing after it; a log made after that is none, and the first is not open. The
/// budget and the switch are the process's, read once, so the test runs in a child of its own.
#[test]
fn the_process_log_ends_after_its_budget() {
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD_TEST, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .env("METAL2VULKAN_LOG_MEMORY", "1")
            .env("METAL2VULKAN_LOG_MEMORY_LINES", "5")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with("metal2vulkan: memory: "))
            .collect();
        let expected: Vec<String> = (0..5)
            .map(|i| format!("metal2vulkan: memory: budget test line {i}"))
            .chain([closing_line(5)])
            .collect();
        assert_eq!(lines, expected, "{stderr}");
        return;
    }
    let log = MemoryLog::new(None).expect("the switch is on and nothing was asked yet");
    for i in 0..10 {
        assert_eq!(log.open(), i <= 5, "line {i}");
        log.line(format!("metal2vulkan: memory: budget test line {i}"));
    }
    assert!(!log.open());
    assert!(MemoryLog::new(None).is_none());
}
